//! 无检查点管理器：用于未注入完整运行时依赖的独立 AgentLoop 嵌入场景。

use oc_protocol::CheckpointPreview;

use crate::domain::repositories::{CheckpointDraft, CheckpointRecord};

use crate::harness::checkpoint::error::CheckpointError;
use crate::harness::checkpoint::ports::{CheckpointFuture, CheckpointManager};
use crate::harness::checkpoint::types::{
    CheckpointRestoreOutcome, RestoreCheckpointRequest, TurnCheckpointContext,
};

/// 不执行任何检查点操作的默认占位实现。
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopCheckpointManager;

impl CheckpointManager for NoopCheckpointManager {
    fn capture_turn_checkpoint(
        &self,
        _context: TurnCheckpointContext,
    ) -> CheckpointFuture<'_, Result<Option<CheckpointDraft>, CheckpointError>> {
        Box::pin(async { Ok(None) })
    }

    fn create_manual(
        &self,
        _session_id: &str,
        _label: Option<String>,
    ) -> CheckpointFuture<'_, Result<CheckpointRecord, CheckpointError>> {
        Box::pin(async { Err(CheckpointError::Disabled) })
    }

    fn list(
        &self,
        _session_id: &str,
    ) -> CheckpointFuture<'_, Result<Vec<CheckpointRecord>, CheckpointError>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn preview(
        &self,
        _session_id: &str,
        _checkpoint_id: &str,
    ) -> CheckpointFuture<'_, Result<CheckpointPreview, CheckpointError>> {
        Box::pin(async { Err(CheckpointError::Disabled) })
    }

    fn restore(
        &self,
        _request: RestoreCheckpointRequest,
    ) -> CheckpointFuture<'_, Result<CheckpointRestoreOutcome, CheckpointError>> {
        Box::pin(async { Err(CheckpointError::Disabled) })
    }

    fn delete(
        &self,
        _session_id: &str,
        _checkpoint_id: &str,
    ) -> CheckpointFuture<'_, Result<bool, CheckpointError>> {
        Box::pin(async { Err(CheckpointError::Disabled) })
    }

    fn recover_interrupted_restores(&self) -> CheckpointFuture<'_, Result<u64, CheckpointError>> {
        Box::pin(async { Ok(0) })
    }
}
