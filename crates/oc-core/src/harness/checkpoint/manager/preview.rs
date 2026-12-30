//! 检查点预览：对话差异、待办差异与工作区文件变更。

use std::collections::HashSet;

use oc_protocol::{
    CheckpointFileChange, CheckpointFileChangeKind, CheckpointPreview, CheckpointWorkspaceStatus,
};

use crate::domain::repositories::CheckpointRecord;
use crate::harness::checkpoint::error::CheckpointError;
use crate::harness::checkpoint::types::{
    GIT_SHADOW_BACKEND_ID, SnapshotChangeKind, SnapshotPolicy, SnapshotRef,
};

use super::DefaultCheckpointManager;

impl DefaultCheckpointManager {
    pub(super) async fn preview_checkpoint(
        &self,
        session_id: &str,
        checkpoint_id: &str,
    ) -> Result<CheckpointPreview, CheckpointError> {
        let session = self.load_session(session_id).await?;
        let checkpoint = self
            .repositories
            .checkpoints
            .get(session_id, checkpoint_id)
            .await?
            .ok_or_else(|| CheckpointError::NotFound(checkpoint_id.to_owned()))?;
        let messages_to_hide = self.messages_to_hide(session_id, &checkpoint).await?;
        let todos_changed = self.todos_changed(session_id, &checkpoint).await?;
        let (workspace_available, files) = self.preview_workspace(&session, &checkpoint).await?;
        Ok(CheckpointPreview {
            checkpoint: checkpoint.to_summary(),
            messages_to_hide,
            workspace_available,
            files,
            todos_changed,
        })
    }

    async fn messages_to_hide(
        &self,
        session_id: &str,
        checkpoint: &CheckpointRecord,
    ) -> Result<u64, CheckpointError> {
        let current = self.repositories.messages.list_messages(session_id).await?;
        let target_chain: HashSet<String> = self
            .repositories
            .messages
            .ancestor_chain_ids(session_id, checkpoint.anchor_message_id.as_deref())
            .await?
            .into_iter()
            .collect();
        Ok(current
            .iter()
            .filter(|message| !target_chain.contains(&message.id))
            .count() as u64)
    }

    async fn todos_changed(
        &self,
        session_id: &str,
        checkpoint: &CheckpointRecord,
    ) -> Result<bool, CheckpointError> {
        let current = self.repositories.todos.list(session_id).await?;
        let saved: Vec<oc_protocol::TodoItem> = serde_json::from_str(&checkpoint.todos_json)?;
        Ok(current != saved)
    }

    async fn preview_workspace(
        &self,
        session: &oc_protocol::Session,
        checkpoint: &CheckpointRecord,
    ) -> Result<(bool, Vec<CheckpointFileChange>), CheckpointError> {
        if checkpoint.workspace_status != CheckpointWorkspaceStatus::Captured {
            return Ok((false, Vec::new()));
        }
        let (Some(backend), Some(reference)) = (
            checkpoint.workspace_backend.as_deref(),
            checkpoint.workspace_ref.as_deref(),
        ) else {
            return Ok((false, Vec::new()));
        };
        if backend != GIT_SHADOW_BACKEND_ID {
            return Ok((false, Vec::new()));
        }
        let settings = self.resolve_settings(session).await?;
        let policy = SnapshotPolicy::from_settings(&settings.checkpoint);
        let workspace = std::path::Path::new(&session.cwd);
        let Ok(current) = self.backend.capture(workspace, &policy).await else {
            return Ok((false, Vec::new()));
        };
        let target = SnapshotRef {
            backend: backend.to_owned(),
            id: reference.to_owned(),
        };
        let Ok(changes) = self
            .backend
            .diff(workspace, &current.reference, &target)
            .await
        else {
            return Ok((false, Vec::new()));
        };
        let files = changes
            .into_iter()
            .map(|change| CheckpointFileChange {
                path: change.path,
                kind: match change.kind {
                    SnapshotChangeKind::Added => CheckpointFileChangeKind::Added,
                    SnapshotChangeKind::Modified => CheckpointFileChangeKind::Modified,
                    SnapshotChangeKind::Deleted => CheckpointFileChangeKind::Deleted,
                },
                bytes: change.bytes,
            })
            .collect();
        Ok((true, files))
    }
}
