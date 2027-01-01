//! 事件触发任务仓储端口。

use super::RepoFuture;
use crate::domain::error::StoreError;
use crate::harness::event_trigger::EventTrigger;

/// 事件触发任务仓储：创建、列出、删除、事件匹配查询与冷却 CAS。
pub trait EventTriggerRepository: Send + Sync {
    /// 插入事件触发定义。
    fn create(&self, trigger: EventTrigger) -> RepoFuture<'_, Result<EventTrigger, StoreError>>;
    /// 列出会话内的事件触发（按创建顺序）。
    fn list(&self, session_id: &str) -> RepoFuture<'_, Result<Vec<EventTrigger>, StoreError>>;
    /// 删除会话内指定触发；返回是否存在并删除。
    fn delete(&self, session_id: &str, id: &str) -> RepoFuture<'_, Result<bool, StoreError>>;
    /// 查询会话内匹配事件名的启用触发。
    fn list_enabled_for_event(
        &self,
        session_id: &str,
        event_name: &str,
    ) -> RepoFuture<'_, Result<Vec<EventTrigger>, StoreError>>;
    /// 冷却 CAS：仅在启用且距离上次触发不短于 `cooldown_ms` 时推进上次触发时间。
    fn claim_fire(
        &self,
        id: &str,
        now_ms: u64,
        cooldown_ms: u64,
    ) -> RepoFuture<'_, Result<bool, StoreError>>;
}
