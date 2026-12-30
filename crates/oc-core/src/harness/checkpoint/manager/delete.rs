//! 检查点删除：独占校验、未完成恢复引用保护与删除事件原子提交。

use oc_protocol::EventKind;
use serde_json::json;

use crate::constants::event_payload;
use crate::domain::repositories::with_unit_of_work;
use crate::harness::checkpoint::error::CheckpointError;

use super::DefaultCheckpointManager;

impl DefaultCheckpointManager {
    pub(super) async fn delete_checkpoint(
        &self,
        session_id: &str,
        checkpoint_id: &str,
    ) -> Result<bool, CheckpointError> {
        let _guard = self.acquire_exclusive(session_id)?;
        let _ = self.load_session(session_id).await?;
        if self
            .repositories
            .checkpoints
            .get(session_id, checkpoint_id)
            .await?
            .is_none()
        {
            return Err(CheckpointError::NotFound(checkpoint_id.to_owned()));
        }
        if self
            .repositories
            .checkpoints
            .referenced_by_incomplete_restore(session_id, checkpoint_id)
            .await?
        {
            return Err(CheckpointError::Conflict(
                "检查点仍被未完成的恢复操作引用".to_owned(),
            ));
        }
        with_unit_of_work(
            &*self.repositories.unit_of_work,
            async |repos| -> Result<bool, CheckpointError> {
                let deleted = repos.checkpoints.delete(session_id, checkpoint_id).await?;
                if deleted {
                    repos
                        .events
                        .append_event(
                            session_id,
                            EventKind::CheckpointDeleted,
                            json!({ event_payload::CHECKPOINT_ID: checkpoint_id }),
                        )
                        .await?;
                }
                Ok(deleted)
            },
        )
        .await
    }
}
