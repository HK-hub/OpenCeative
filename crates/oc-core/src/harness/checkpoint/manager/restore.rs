//! 会话检查点恢复协调：参数校验、目标解析、工作区恢复编排与结果提交。

use crate::domain::repositories::CheckpointRecord;
use crate::harness::checkpoint::error::CheckpointError;
use crate::harness::checkpoint::types::{CheckpointRestoreOutcome, RestoreCheckpointRequest};

use super::DefaultCheckpointManager;
use super::restore_commit::RestoreCommit;
use super::restore_workspace::{WorkspaceRestoreRequest, restore_workspace};

impl DefaultCheckpointManager {
    pub(super) async fn restore_checkpoint(
        &self,
        request: RestoreCheckpointRequest,
    ) -> Result<CheckpointRestoreOutcome, CheckpointError> {
        validate_restore_selection(&request)?;
        let _guard = self.acquire_exclusive(&request.session_id)?;
        let session = self.load_session(&request.session_id).await?;
        let settings = self.resolve_settings(&session).await?;
        if !settings.checkpoint.enabled {
            return Err(CheckpointError::Disabled);
        }
        let target = self.load_target(&request).await?;
        if request.restore_conversation && self.has_pending_inbox(&request.session_id).await? {
            return Err(CheckpointError::Conflict(
                "会话存在 pending Inbox 消息，禁止恢复对话".to_owned(),
            ));
        }
        let previous_head = self
            .repositories
            .messages
            .active_head_message_id(&request.session_id)
            .await?;
        let current_todos = self.repositories.todos.list(&request.session_id).await?;
        let workspace = if request.restore_workspace {
            let context = WorkspaceRestoreRequest {
                session: &session,
                target: &target,
                settings: &settings.checkpoint,
                previous_head: previous_head.as_deref(),
                current_todos: &current_todos,
                request: &request,
            };
            Some(restore_workspace(self, &context).await?)
        } else {
            None
        };
        RestoreCommit {
            manager: self,
            request: &request,
            target: &target,
            previous_head: &previous_head,
            workspace: workspace.as_ref(),
        }
        .run()
        .await
    }

    async fn load_target(
        &self,
        request: &RestoreCheckpointRequest,
    ) -> Result<CheckpointRecord, CheckpointError> {
        self.repositories
            .checkpoints
            .get(&request.session_id, &request.checkpoint_id)
            .await?
            .ok_or_else(|| CheckpointError::NotFound(request.checkpoint_id.clone()))
    }

    async fn has_pending_inbox(&self, session_id: &str) -> Result<bool, CheckpointError> {
        Ok(self.repositories.inbox.count_pending(session_id).await? > 0)
    }
}

fn validate_restore_selection(request: &RestoreCheckpointRequest) -> Result<(), CheckpointError> {
    if !request.restore_conversation && !request.restore_workspace && !request.restore_todos {
        return Err(CheckpointError::InvalidArguments(
            "至少需要选择对话、工作区或待办之一".to_owned(),
        ));
    }
    Ok(())
}
