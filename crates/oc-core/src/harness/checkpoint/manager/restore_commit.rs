//! 检查点恢复提交：时间线/待办/Goal 与恢复记录状态在同一事务内原子提交。

use oc_protocol::{CheckpointWorkspaceStatus, EventKind, GoalStatus, SessionGoal, TodoItem};
use serde_json::json;

use crate::constants::event_payload;
use crate::domain::repositories::{
    CheckpointRecord, CheckpointRestoreDraft, CheckpointRestoreStatus, Repositories,
    with_unit_of_work,
};
use crate::harness::checkpoint::error::CheckpointError;
use crate::harness::checkpoint::types::{
    CheckpointRestoreOutcome, REASON_CHECKPOINT_RESTORED, RestoreCheckpointRequest,
};

use super::DefaultCheckpointManager;
use super::restore_workspace::WorkspaceRestoreResult;

/// 一次待提交的检查点恢复。
pub(super) struct RestoreCommit<'a> {
    pub(super) manager: &'a DefaultCheckpointManager,
    pub(super) request: &'a RestoreCheckpointRequest,
    pub(super) target: &'a CheckpointRecord,
    pub(super) previous_head: &'a Option<String>,
    pub(super) workspace: Option<&'a WorkspaceRestoreResult>,
}

impl RestoreCommit<'_> {
    pub(super) async fn run(self) -> Result<CheckpointRestoreOutcome, CheckpointError> {
        let new_head = if self.request.restore_conversation {
            self.target.anchor_message_id.clone()
        } else {
            self.previous_head.clone()
        };
        let now = self.manager.clock.now_ms();
        let result = with_unit_of_work(
            &*self.manager.repositories.unit_of_work,
            async |repos| -> Result<CheckpointRecord, CheckpointError> {
                let restore_id = self.ensure_restore_record(repos, now).await?;
                self.apply_changes(repos, &restore_id, &new_head, now)
                    .await?;
                Ok(repos
                    .checkpoints
                    .get(&self.request.session_id, &self.request.checkpoint_id)
                    .await?
                    .unwrap_or_else(|| self.target.clone()))
            },
        )
        .await;
        match result {
            Ok(checkpoint) => Ok(self.build_outcome(checkpoint, new_head)),
            Err(error) => {
                self.mark_failed(&error).await;
                Err(error)
            }
        }
    }

    async fn ensure_restore_record(
        &self,
        repos: &Repositories,
        now: u64,
    ) -> Result<String, CheckpointError> {
        if let Some(workspace) = self.workspace {
            return Ok(workspace.restore_id.clone());
        }
        let id = self.manager.ids.new_id();
        repos
            .checkpoints
            .create_restore(CheckpointRestoreDraft {
                id: id.clone(),
                session_id: self.request.session_id.clone(),
                checkpoint_id: self.target.id.clone(),
                safety_checkpoint_id: None,
                restore_conversation: self.request.restore_conversation,
                restore_workspace: false,
                restore_todos: self.request.restore_todos,
                previous_head_message_id: self.previous_head.clone(),
                created_at_ms: now,
            })
            .await?;
        Ok(id)
    }

    async fn apply_changes(
        &self,
        repos: &Repositories,
        restore_id: &str,
        new_head: &Option<String>,
        now: u64,
    ) -> Result<(), CheckpointError> {
        if self.request.restore_conversation {
            repos
                .messages
                .set_active_head(
                    &self.request.session_id,
                    self.target.anchor_message_id.as_deref(),
                    now,
                )
                .await?;
            pause_active_goal(repos, &self.request.session_id, now).await?;
        }
        if self.request.restore_todos {
            let todos: Vec<TodoItem> = serde_json::from_str(&self.target.todos_json)?;
            repos.todos.replace(&self.request.session_id, todos).await?;
        }
        self.append_restored_event(repos, new_head).await?;
        repos
            .checkpoints
            .update_restore_status(restore_id, CheckpointRestoreStatus::Committed, None, now)
            .await?;
        Ok(())
    }

    async fn append_restored_event(
        &self,
        repos: &Repositories,
        new_head: &Option<String>,
    ) -> Result<(), CheckpointError> {
        let (changed, deleted, _) = self.workspace_counts();
        let status = self
            .request
            .restore_workspace
            .then_some(CheckpointWorkspaceStatus::Captured);
        repos
            .events
            .append_event(
                &self.request.session_id,
                EventKind::CheckpointRestored,
                json!({
                    event_payload::CHECKPOINT_ID: self.target.id,
                    event_payload::SAFETY_CHECKPOINT_ID: self.safety_checkpoint_id(),
                    event_payload::RESTORE_CONVERSATION: self.request.restore_conversation,
                    event_payload::RESTORE_WORKSPACE: self.request.restore_workspace,
                    event_payload::RESTORE_TODOS: self.request.restore_todos,
                    event_payload::NEW_HEAD_MESSAGE_ID: new_head,
                    event_payload::WORKSPACE_RESTORE_STATUS: status.map(|value| value.as_str()),
                    event_payload::CHANGED_FILES: changed,
                    event_payload::DELETED_FILES: deleted,
                }),
            )
            .await?;
        Ok(())
    }

    fn build_outcome(
        &self,
        checkpoint: CheckpointRecord,
        new_head: Option<String>,
    ) -> CheckpointRestoreOutcome {
        let (changed_files, deleted_files, skipped_files) = self.workspace_counts();
        CheckpointRestoreOutcome {
            checkpoint,
            safety_checkpoint_id: self.safety_checkpoint_id(),
            restore_conversation: self.request.restore_conversation,
            restore_workspace: self.request.restore_workspace,
            restore_todos: self.request.restore_todos,
            new_head_message_id: new_head,
            workspace_restore_status: self
                .request
                .restore_workspace
                .then_some(CheckpointWorkspaceStatus::Captured),
            changed_files,
            deleted_files,
            skipped_files,
        }
    }

    fn workspace_counts(&self) -> (u64, u64, u64) {
        match self.workspace {
            Some(workspace) => (
                workspace.report.changed.len() as u64,
                workspace.report.deleted.len() as u64,
                workspace.report.skipped.len() as u64,
            ),
            None => (0, 0, 0),
        }
    }

    fn safety_checkpoint_id(&self) -> Option<String> {
        self.workspace
            .map(|workspace| workspace.safety_checkpoint_id.clone())
    }

    async fn mark_failed(&self, error: &CheckpointError) {
        let Some(workspace) = self.workspace else {
            return;
        };
        let _ = self
            .manager
            .repositories
            .checkpoints
            .update_restore_status(
                &workspace.restore_id,
                CheckpointRestoreStatus::Failed,
                Some(error.failure_code()),
                self.manager.clock.now_ms(),
            )
            .await;
    }
}

async fn pause_active_goal(
    repos: &Repositories,
    session_id: &str,
    now_ms: u64,
) -> Result<(), CheckpointError> {
    let Some(current) = repos.goals.get(session_id).await? else {
        return Ok(());
    };
    if current.status != GoalStatus::Active {
        return Ok(());
    }
    let updated = SessionGoal {
        status: GoalStatus::Paused,
        revision: current.revision.saturating_add(1),
        last_reason: Some(REASON_CHECKPOINT_RESTORED.to_owned()),
        updated_at_ms: now_ms,
        ..current.clone()
    };
    repos
        .goals
        .update(session_id, current.revision, updated)
        .await?;
    Ok(())
}
