//! 检查点工作区恢复：恢复前安全快照、恢复操作记录、快照恢复与失败标记。

use std::path::Path;

use oc_protocol::{CheckpointKind, CheckpointWorkspaceStatus, Session, TodoItem};

use crate::domain::repositories::{
    CheckpointDraft, CheckpointRecord, CheckpointRestoreDraft, CheckpointRestoreStatus,
    with_unit_of_work,
};
use crate::harness::checkpoint::CheckpointSettings;
use crate::harness::checkpoint::error::CheckpointError;
use crate::harness::checkpoint::types::{
    GIT_SHADOW_BACKEND_ID, RestoreCheckpointRequest, RestorePolicy, SnapshotCapture,
    SnapshotPolicy, SnapshotRef, SnapshotRestoreReport,
};

use super::DefaultCheckpointManager;
use super::capture::append_created_event;

const ERROR_PARTIALLY_RESTORED: &str = "workspace_partially_restored";

/// 工作区恢复所需上下文。
pub(super) struct WorkspaceRestoreRequest<'a> {
    pub(super) session: &'a Session,
    pub(super) target: &'a CheckpointRecord,
    pub(super) settings: &'a CheckpointSettings,
    pub(super) previous_head: Option<&'a str>,
    pub(super) current_todos: &'a [TodoItem],
    pub(super) request: &'a RestoreCheckpointRequest,
}

/// 已完成且待提交的工作区恢复结果。
pub(super) struct WorkspaceRestoreResult {
    pub(super) safety_checkpoint_id: String,
    pub(super) restore_id: String,
    pub(super) report: SnapshotRestoreReport,
}

pub(super) async fn restore_workspace(
    manager: &DefaultCheckpointManager,
    request: &WorkspaceRestoreRequest<'_>,
) -> Result<WorkspaceRestoreResult, CheckpointError> {
    let target_ref = target_reference(request.target)?;
    let policy = SnapshotPolicy::from_settings(request.settings);
    let workspace = Path::new(&request.session.cwd);
    let safety_capture = manager
        .backend
        .capture(workspace, &policy)
        .await
        .map_err(|error| {
            CheckpointError::Workspace(format!("恢复前安全快照失败：{}", error.failure_code()))
        })?;
    let safety_id = manager.ids.new_id();
    let restore_id = manager.ids.new_id();
    let start = RestoreStart {
        safety_id: &safety_id,
        restore_id: &restore_id,
        capture: &safety_capture,
        now_ms: manager.clock.now_ms(),
    };
    record_restore_start(manager, request, start).await?;
    let report = run_restore(
        manager,
        workspace,
        &target_ref,
        request.settings,
        &restore_id,
    )
    .await?;
    let finish = WorkspaceFinish {
        safety_id,
        restore_id,
        report,
    };
    finish_workspace_restore(manager, request, finish).await
}

struct RestoreStart<'a> {
    safety_id: &'a str,
    restore_id: &'a str,
    capture: &'a SnapshotCapture,
    now_ms: u64,
}

struct WorkspaceFinish {
    safety_id: String,
    restore_id: String,
    report: SnapshotRestoreReport,
}

fn target_reference(target: &CheckpointRecord) -> Result<SnapshotRef, CheckpointError> {
    let (Some(backend), Some(reference), true) = (
        target.workspace_backend.as_deref(),
        target.workspace_ref.as_deref(),
        target.workspace_status == CheckpointWorkspaceStatus::Captured,
    ) else {
        return Err(CheckpointError::Workspace(
            "目标检查点没有可恢复的工作区快照".to_owned(),
        ));
    };
    if backend != GIT_SHADOW_BACKEND_ID {
        return Err(CheckpointError::Workspace(
            "目标检查点工作区后端不受支持".to_owned(),
        ));
    }
    Ok(SnapshotRef {
        backend: backend.to_owned(),
        id: reference.to_owned(),
    })
}

async fn record_restore_start(
    manager: &DefaultCheckpointManager,
    request: &WorkspaceRestoreRequest<'_>,
    start: RestoreStart<'_>,
) -> Result<(), CheckpointError> {
    let draft = CheckpointDraft {
        id: start.safety_id.to_owned(),
        session_id: request.request.session_id.clone(),
        kind: CheckpointKind::SafetyRestore,
        label: None,
        run_id: None,
        turn_id: None,
        anchor_message_id: request.previous_head.map(str::to_owned),
        workspace_backend: Some(start.capture.reference.backend.clone()),
        workspace_ref: Some(start.capture.reference.id.clone()),
        workspace_status: CheckpointWorkspaceStatus::Captured,
        file_count: start.capture.file_count,
        total_bytes: start.capture.total_bytes,
        todos_json: serde_json::to_string(request.current_todos)?,
        origin_checkpoint_id: Some(request.target.id.clone()),
        created_at_ms: start.now_ms,
    };
    let restore = CheckpointRestoreDraft {
        id: start.restore_id.to_owned(),
        session_id: request.request.session_id.clone(),
        checkpoint_id: request.target.id.clone(),
        safety_checkpoint_id: Some(start.safety_id.to_owned()),
        restore_conversation: request.request.restore_conversation,
        restore_workspace: true,
        restore_todos: request.request.restore_todos,
        previous_head_message_id: request.previous_head.map(str::to_owned),
        created_at_ms: start.now_ms,
    };
    with_unit_of_work(
        &*manager.repositories.unit_of_work,
        async |repos| -> Result<(), CheckpointError> {
            let saved = repos.checkpoints.create(draft).await?;
            append_created_event(repos, &saved).await?;
            repos.checkpoints.create_restore(restore).await?;
            Ok(())
        },
    )
    .await
}

async fn run_restore(
    manager: &DefaultCheckpointManager,
    workspace: &Path,
    target: &SnapshotRef,
    settings: &CheckpointSettings,
    restore_id: &str,
) -> Result<SnapshotRestoreReport, CheckpointError> {
    let policy = RestorePolicy::from_settings(settings);
    match manager.backend.restore(workspace, target, &policy).await {
        Ok(report) => Ok(report),
        Err(error) => {
            mark_failed(manager, restore_id, error.failure_code()).await;
            Err(error)
        }
    }
}

async fn finish_workspace_restore(
    manager: &DefaultCheckpointManager,
    request: &WorkspaceRestoreRequest<'_>,
    finish: WorkspaceFinish,
) -> Result<WorkspaceRestoreResult, CheckpointError> {
    if !finish.report.skipped.is_empty() {
        tracing::warn!(
            session_id = %request.request.session_id,
            skipped = finish.report.skipped.len(),
            "工作区恢复存在无法写入的路径，保留安全检查点"
        );
        mark_failed(manager, &finish.restore_id, ERROR_PARTIALLY_RESTORED).await;
        return Err(CheckpointError::Workspace(
            "工作区恢复存在无法写入的路径".to_owned(),
        ));
    }
    manager
        .repositories
        .checkpoints
        .update_restore_status(
            &finish.restore_id,
            CheckpointRestoreStatus::WorkspaceRestored,
            None,
            manager.clock.now_ms(),
        )
        .await?;
    Ok(WorkspaceRestoreResult {
        safety_checkpoint_id: finish.safety_id,
        restore_id: finish.restore_id,
        report: finish.report,
    })
}

async fn mark_failed(manager: &DefaultCheckpointManager, restore_id: &str, code: &str) {
    let _ = manager
        .repositories
        .checkpoints
        .update_restore_status(
            restore_id,
            CheckpointRestoreStatus::Failed,
            Some(code),
            manager.clock.now_ms(),
        )
        .await;
}
