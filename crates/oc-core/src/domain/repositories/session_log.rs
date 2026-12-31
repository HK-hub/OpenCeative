//! 会话事件日志仓储端口：追加式日志读取、`derive_messages` 投影与重建。

use oc_protocol::MessageNode;

use super::RepoFuture;
use crate::domain::error::StoreError;
use crate::domain::session_log::SessionLogEntry;

/// 会话事件日志仓储（日志由消息/分叉/头变更在同一事务内追加）。
pub trait SessionLogRepository: Send + Sync {
    /// 按 `seq` 升序读取会话全部日志条目。
    fn list_entries(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Vec<SessionLogEntry>, StoreError>>;
    /// 仅从日志重放得出当前活动消息链（不读取 `messages` 投影）。
    fn derive_messages(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Vec<MessageNode>, StoreError>>;
    /// 校验 `messages` 投影与日志派生结果一致。
    fn verify_projection(&self, session_id: &str) -> RepoFuture<'_, Result<bool, StoreError>>;
    /// 从日志重建 `messages` 投影与活动时间线头，返回重建后的消息链。
    fn rebuild_messages(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Vec<MessageNode>, StoreError>>;
}
