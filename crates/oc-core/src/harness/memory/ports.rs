//! 记忆端口：存储、检索、排序、时间衰减与写入门禁。
//!
//! 应用层只依赖这些 trait；SQLite、向量库或文件后端都只是可替换实现。

use std::future::Future;
use std::pin::Pin;

use super::entry::{MemoryDraft, MemoryEntry, MemoryFilter, MemoryHit, MemoryQuery};
use super::error::MemoryError;

/// 记忆端口异步结果类型。
pub type MemoryFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 记忆存储端口：写入、读取、删除与列举。
pub trait MemoryStore: Send + Sync {
    /// 写入或更新一条记忆；同一作用域内正文相同则视为同一条。
    fn upsert(&self, draft: MemoryDraft) -> MemoryFuture<'_, Result<MemoryEntry, MemoryError>>;
    /// 按标识读取记忆。
    fn get(&self, id: &str) -> MemoryFuture<'_, Result<Option<MemoryEntry>, MemoryError>>;
    /// 按标识删除记忆；返回是否确实删除。
    fn delete(&self, id: &str) -> MemoryFuture<'_, Result<bool, MemoryError>>;
    /// 按过滤条件列举记忆。
    fn list(&self, filter: MemoryFilter)
    -> MemoryFuture<'_, Result<Vec<MemoryEntry>, MemoryError>>;
    /// 记录一批记忆被召回；用于使用频次与最近使用时间。
    fn record_recall(
        &self,
        ids: &[String],
        now_ms: u64,
    ) -> MemoryFuture<'_, Result<(), MemoryError>>;
}

/// 记忆检索端口：返回与查询相关的候选（未排序也可）。
pub trait MemoryRetriever: Send + Sync {
    /// 按查询检索记忆。
    fn retrieve(
        &self,
        query: MemoryQuery,
    ) -> MemoryFuture<'_, Result<Vec<MemoryEntry>, MemoryError>>;
}

/// 记忆排序端口：把候选条目转成有序命中。
pub trait MemoryRanker: Send + Sync {
    /// 按综合得分排序候选；实现必须保证结果确定（同分按 id 升序）。
    fn rank(&self, candidates: Vec<MemoryEntry>, terms: &[String], now_ms: u64) -> Vec<MemoryHit>;
}

/// 时间衰减策略：越久未更新的记忆权重越低。
pub trait MemoryDecayPolicy: Send + Sync {
    /// 返回 `(0.0, 1.0]` 区间内的衰减因子。
    fn factor(&self, age_ms: u64) -> f32;
}

/// 记忆写入门禁：校验、脱敏与截断。
pub trait MemoryWritePolicy: Send + Sync {
    /// 校验并规范化写入草稿。
    fn prepare(&self, draft: MemoryDraft) -> Result<MemoryDraft, MemoryError>;
}
