//! 用户问题组仓储端口：持久化待回答问题与解决/关闭状态。

use crate::domain::error::StoreError;
use crate::harness::question::{QuestionRecord, QuestionStatus};

use super::RepoFuture;

/// 标记问题组已解决时的条件更新结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestionTransition {
    /// 成功从 `pending` 迁移到 `resolved`。
    Resolved,
    /// 记录存在但已不是 `pending`（并发或重复提交）。
    AlreadyClosed,
    /// 记录不存在。
    NotFound,
}

/// 用户问题组仓储端口。
pub trait QuestionRepository: Send + Sync {
    /// 写入一条待回答问题组记录；重复标识必须失败。
    fn create_pending(&self, record: QuestionRecord) -> RepoFuture<'_, Result<(), StoreError>>;
    /// 读取仍处于 `pending` 状态的记录；不存在或已关闭返回 `None`。
    fn get_pending(
        &self,
        question_id: &str,
    ) -> RepoFuture<'_, Result<Option<QuestionRecord>, StoreError>>;
    /// 列出指定会话仍处于 `pending` 状态的记录（按创建时间排序）。
    fn list_pending(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Vec<QuestionRecord>, StoreError>>;
    /// 列出全部会话仍处于 `pending` 状态的记录（按创建时间排序）。
    fn list_all_pending(&self) -> RepoFuture<'_, Result<Vec<QuestionRecord>, StoreError>>;
    /// 条件更新 `pending → resolved`，写入答案与解决时间。
    fn mark_resolved(
        &self,
        question_id: &str,
        answers_json: &str,
        supplement: Option<&str>,
        resolved_at_ms: u64,
    ) -> RepoFuture<'_, Result<QuestionTransition, StoreError>>;
    /// 条件更新 `pending → status`（取消或过期）；返回是否实际发生迁移。
    fn mark_closed(
        &self,
        question_id: &str,
        status: QuestionStatus,
        resolved_at_ms: u64,
    ) -> RepoFuture<'_, Result<bool, StoreError>>;
}
