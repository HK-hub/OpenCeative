//! 检查点端口：可替换工作区快照后端与管理器契约。

use std::future::Future;
use std::path::Path;
use std::pin::Pin;

use oc_protocol::CheckpointPreview;

use crate::domain::repositories::{CheckpointDraft, CheckpointRecord};

use super::error::CheckpointError;
use super::types::{
    CheckpointRestoreOutcome, RestoreCheckpointRequest, RestorePolicy, SnapshotCapture,
    SnapshotChange, SnapshotPolicy, SnapshotRef, SnapshotRestoreReport, TurnCheckpointContext,
};

/// 检查点异步结果类型。
pub type CheckpointFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 工作区快照后端端口（Git 影子库、未来 CoW 后端等）。
pub trait WorkspaceSnapshotBackend: Send + Sync {
    /// 捕获工作区快照。
    fn capture(
        &self,
        workspace: &Path,
        policy: &SnapshotPolicy,
    ) -> CheckpointFuture<'_, Result<SnapshotCapture, CheckpointError>>;
    /// 比较两个快照引用。
    fn diff(
        &self,
        workspace: &Path,
        from: &SnapshotRef,
        to: &SnapshotRef,
    ) -> CheckpointFuture<'_, Result<Vec<SnapshotChange>, CheckpointError>>;
    /// 将工作区恢复为目标快照。
    fn restore(
        &self,
        workspace: &Path,
        target: &SnapshotRef,
        policy: &RestorePolicy,
    ) -> CheckpointFuture<'_, Result<SnapshotRestoreReport, CheckpointError>>;
    /// 清理未引用对象（有界、尽力而为）。
    fn prune(&self, keep: &[SnapshotRef]) -> CheckpointFuture<'_, Result<(), CheckpointError>>;
}

/// 检查点编排端口；组合根注入默认实现。
pub trait CheckpointManager: Send + Sync {
    /// 捕获 turn 开始前检查点草稿；工作区失败降级为 `skipped/failed`，不阻塞 turn。
    fn capture_turn_checkpoint(
        &self,
        context: TurnCheckpointContext,
    ) -> CheckpointFuture<'_, Result<Option<CheckpointDraft>, CheckpointError>>;
    /// 手动创建检查点；工作区快照必须成功。
    fn create_manual(
        &self,
        session_id: &str,
        label: Option<String>,
    ) -> CheckpointFuture<'_, Result<CheckpointRecord, CheckpointError>>;
    /// 列出检查点摘要。
    fn list(
        &self,
        session_id: &str,
    ) -> CheckpointFuture<'_, Result<Vec<CheckpointRecord>, CheckpointError>>;
    /// 预览恢复影响。
    fn preview(
        &self,
        session_id: &str,
        checkpoint_id: &str,
    ) -> CheckpointFuture<'_, Result<CheckpointPreview, CheckpointError>>;
    /// 选择性恢复对话/工作区/待办。
    fn restore(
        &self,
        request: RestoreCheckpointRequest,
    ) -> CheckpointFuture<'_, Result<CheckpointRestoreOutcome, CheckpointError>>;
    /// 删除检查点。
    fn delete(
        &self,
        session_id: &str,
        checkpoint_id: &str,
    ) -> CheckpointFuture<'_, Result<bool, CheckpointError>>;
    /// 启动恢复：标记未完成恢复操作为 interrupted，返回处理数量。
    fn recover_interrupted_restores(&self) -> CheckpointFuture<'_, Result<u64, CheckpointError>>;
}
