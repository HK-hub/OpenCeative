//! 后台任务持久化仓储接口。

use super::{RepoFuture, StoreError};
use crate::harness::background::{
    BackgroundTaskFinish, BackgroundTaskRecord, BackgroundTaskSnapshot,
};

/// 后台任务仓储端口：running 插入、终态写回、查询与重启恢复。
pub trait BackgroundTaskRepository: Send + Sync {
    /// 插入一条 `running` 任务记录。
    fn insert_running(
        &self,
        snapshot: &BackgroundTaskSnapshot,
    ) -> RepoFuture<'_, Result<(), StoreError>>;
    /// 写入终态（状态、退出码、结束时间、输出计数与尾部输出字节）。
    fn finish(&self, finish: &BackgroundTaskFinish) -> RepoFuture<'_, Result<(), StoreError>>;
    /// 按标识读取任务记录（含持久化尾部输出）。
    fn get(&self, id: &str) -> RepoFuture<'_, Result<Option<BackgroundTaskRecord>, StoreError>>;
    /// 列出会话全部任务记录（按启动时间、id 排序）。
    fn list_by_session(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Vec<BackgroundTaskRecord>, StoreError>>;
    /// 将遗留 `running` 记录批量标记为 `interrupted`，返回受影响行数。
    fn mark_running_interrupted(&self, now_ms: u64) -> RepoFuture<'_, Result<u64, StoreError>>;
    /// 列出尚未回灌的终态任务（按启动时间排序，最多 `limit` 条）。
    fn list_undelivered_terminal(
        &self,
        limit: u32,
    ) -> RepoFuture<'_, Result<Vec<BackgroundTaskRecord>, StoreError>>;
    /// 标记任务完成回灌已投递。
    fn mark_delivered(&self, id: &str, now_ms: u64) -> RepoFuture<'_, Result<(), StoreError>>;
}
