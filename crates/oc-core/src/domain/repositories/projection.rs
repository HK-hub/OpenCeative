//! 事件投影与摘要仓储端口。

use oc_protocol::{Event, SessionSummary};

use crate::domain::error::StoreError;
use crate::domain::projection::session_summary::{ProjectionRebuildReport, SessionSummaryRecord};
use crate::domain::repositories::RepoFuture;

/// 事件投影端口：把只追加事件折叠为可查询读模型，并支持从事件日志重建。
pub trait Projection: Send + Sync {
    /// 投影稳定名称（用于日志与指标）。
    fn name(&self) -> &'static str;

    /// 当前投影状态版本；持久化检查点版本不一致时必须重建。
    fn schema_version(&self) -> u32;

    /// 增量应用单条已提交事件；序号不连续时返回 [`StoreError::ProjectionSequence`]。
    fn apply(&self, event: &Event) -> RepoFuture<'_, Result<(), StoreError>>;

    /// 删除检查点并从事件日志完整重建单个会话。
    ///
    /// 会话不存在时清理孤儿检查点并返回 `None`。
    fn rebuild_session(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Option<SessionSummary>, StoreError>>;

    /// 从事件日志重建全部会话的投影并返回统计。
    fn rebuild_all(&self) -> RepoFuture<'_, Result<ProjectionRebuildReport, StoreError>>;
}

/// 会话摘要检查点仓储端口。
pub trait SessionSummaryRepository: Send + Sync {
    /// 读取单个会话摘要检查点（含生成它的状态版本）。
    fn get(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Option<SessionSummaryRecord>, StoreError>>;

    /// 列出全部会话摘要检查点（按最近更新倒序）。
    fn list(&self) -> RepoFuture<'_, Result<Vec<SessionSummaryRecord>, StoreError>>;

    /// 覆盖写入会话摘要检查点。
    fn save(&self, record: SessionSummaryRecord) -> RepoFuture<'_, Result<(), StoreError>>;

    /// 删除会话摘要检查点；返回是否存在。
    fn delete(&self, session_id: &str) -> RepoFuture<'_, Result<bool, StoreError>>;
}
