//! 自动 turn 检查点与手动检查点创建。

use oc_protocol::{CheckpointKind, CheckpointWorkspaceStatus, EventKind};
use serde_json::json;

use crate::constants::event_payload;
use crate::domain::repositories::{CheckpointDraft, CheckpointRecord, with_unit_of_work};
use crate::harness::checkpoint::error::CheckpointError;
use crate::harness::checkpoint::types::{
    MAX_CHECKPOINT_LABEL_CHARS, SnapshotPolicy, TurnCheckpointContext,
};

use super::DefaultCheckpointManager;

impl DefaultCheckpointManager {
    pub(super) async fn capture_turn(
        &self,
        context: TurnCheckpointContext,
    ) -> Result<Option<CheckpointDraft>, CheckpointError> {
        if !context.settings.enabled || !context.settings.capture_on_turn_start {
            return Ok(None);
        }
        let policy = SnapshotPolicy::from_settings(&context.settings);
        let (workspace_status, backend, reference, file_count, total_bytes) =
            match self.backend.capture(&context.cwd, &policy).await {
                Ok(capture) => (
                    CheckpointWorkspaceStatus::Captured,
                    Some(capture.reference.backend),
                    Some(capture.reference.id),
                    capture.file_count,
                    capture.total_bytes,
                ),
                Err(error) => {
                    let status = match error {
                        CheckpointError::TooBroad(_) | CheckpointError::BudgetExceeded(_) => {
                            CheckpointWorkspaceStatus::Skipped
                        }
                        _ => CheckpointWorkspaceStatus::Failed,
                    };
                    tracing::warn!(
                        session_id = %context.session_id,
                        code = error.failure_code(),
                        "自动检查点工作区快照失败，turn 继续"
                    );
                    (status, None, None, 0, 0)
                }
            };
        Ok(Some(CheckpointDraft {
            id: self.ids.new_id(),
            session_id: context.session_id,
            kind: CheckpointKind::AutoTurn,
            label: None,
            run_id: Some(context.run_id),
            turn_id: Some(context.turn_id),
            anchor_message_id: context.head_message_id,
            workspace_backend: backend,
            workspace_ref: reference,
            workspace_status,
            file_count,
            total_bytes,
            todos_json: serde_json::to_string(&context.todos)?,
            origin_checkpoint_id: None,
            created_at_ms: self.clock.now_ms(),
        }))
    }

    pub(super) async fn create_manual_checkpoint(
        &self,
        session_id: &str,
        label: Option<String>,
    ) -> Result<CheckpointRecord, CheckpointError> {
        let _guard = self.acquire_exclusive(session_id)?;
        let session = self.load_session(session_id).await?;
        let settings = self.resolve_settings(&session).await?;
        if !settings.checkpoint.enabled {
            return Err(CheckpointError::Disabled);
        }
        let label = validate_label(label)?;
        let anchor = self
            .repositories
            .messages
            .active_head_message_id(session_id)
            .await?;
        let todos = self.repositories.todos.list(session_id).await?;
        let policy = SnapshotPolicy::from_settings(&settings.checkpoint);
        let capture = self
            .backend
            .capture(std::path::Path::new(&session.cwd), &policy)
            .await?;
        let draft = CheckpointDraft {
            id: self.ids.new_id(),
            session_id: session_id.to_owned(),
            kind: CheckpointKind::Manual,
            label,
            run_id: None,
            turn_id: None,
            anchor_message_id: anchor,
            workspace_backend: Some(capture.reference.backend),
            workspace_ref: Some(capture.reference.id),
            workspace_status: CheckpointWorkspaceStatus::Captured,
            file_count: capture.file_count,
            total_bytes: capture.total_bytes,
            todos_json: serde_json::to_string(&todos)?,
            origin_checkpoint_id: None,
            created_at_ms: self.clock.now_ms(),
        };
        self.persist_manual_checkpoint(draft, settings.checkpoint.retention_count)
            .await
    }

    async fn persist_manual_checkpoint(
        &self,
        draft: CheckpointDraft,
        retention: usize,
    ) -> Result<CheckpointRecord, CheckpointError> {
        let session_id = draft.session_id.clone();
        with_unit_of_work(
            &*self.repositories.unit_of_work,
            async |repos| -> Result<CheckpointRecord, CheckpointError> {
                let saved = repos.checkpoints.create(draft).await?;
                append_created_event(repos, &saved).await?;
                let deleted = repos
                    .checkpoints
                    .prune(&session_id, retention, std::slice::from_ref(&saved.id))
                    .await?;
                for id in deleted {
                    repos
                        .events
                        .append_event(
                            &session_id,
                            EventKind::CheckpointDeleted,
                            json!({ event_payload::CHECKPOINT_ID: id }),
                        )
                        .await?;
                }
                Ok(saved)
            },
        )
        .await
    }
}

pub(super) async fn append_created_event(
    repos: &crate::domain::repositories::Repositories,
    record: &CheckpointRecord,
) -> Result<(), CheckpointError> {
    repos
        .events
        .append_event(
            &record.session_id,
            EventKind::CheckpointCreated,
            json!({
                event_payload::CHECKPOINT_ID: record.id,
                event_payload::KIND: record.kind.as_str(),
                event_payload::ORDINAL: record.ordinal,
                event_payload::ANCHOR_MESSAGE_ID: record.anchor_message_id,
                event_payload::WORKSPACE_STATUS: record.workspace_status.as_str(),
            }),
        )
        .await?;
    Ok(())
}

fn validate_label(label: Option<String>) -> Result<Option<String>, CheckpointError> {
    match label {
        None => Ok(None),
        Some(label) => {
            let trimmed = label.trim();
            if trimmed.is_empty()
                || trimmed.chars().count() > MAX_CHECKPOINT_LABEL_CHARS
                || trimmed.chars().any(char::is_control)
            {
                return Err(CheckpointError::InvalidArguments(format!(
                    "检查点标签必须为 1..={MAX_CHECKPOINT_LABEL_CHARS} 个不含控制字符的字符"
                )));
            }
            Ok(Some(trimmed.to_owned()))
        }
    }
}
