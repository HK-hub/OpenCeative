//! 会话目标仓储端口。

use oc_protocol::SessionGoal;

use crate::domain::error::StoreError;

use super::RepoFuture;

/// 会话目标仓储端口；每次写入必须在同一事务内更新目标行并追加对应事件。
pub trait GoalRepository: Send + Sync {
    /// 读取指定会话的当前目标。
    fn get(&self, session_id: &str) -> RepoFuture<'_, Result<Option<SessionGoal>, StoreError>>;
    /// 插入或替换目标行并追加 `GoalUpdated`（`action` 为 `created` 或 `replaced`）。
    fn put(
        &self,
        session_id: &str,
        goal: SessionGoal,
        action: &str,
    ) -> RepoFuture<'_, Result<SessionGoal, StoreError>>;
    /// 以 `expected_revision` 做乐观并发更新并追加 `GoalUpdated`（`action=updated`）。
    ///
    /// 行不存在或版本不匹配返回 [`StoreError::NotFound`]。
    fn update(
        &self,
        session_id: &str,
        expected_revision: u64,
        goal: SessionGoal,
    ) -> RepoFuture<'_, Result<SessionGoal, StoreError>>;
    /// 删除目标行并追加 `GoalCleared`；返回是否存在并删除。
    fn clear(&self, session_id: &str) -> RepoFuture<'_, Result<bool, StoreError>>;
}
