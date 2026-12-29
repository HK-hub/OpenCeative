//! Embedding 提供者端口。

use crate::harness::memory::{MemoryError, MemoryFuture};

/// 文本向量化端口；实现必须按输入顺序返回等长向量。
pub trait EmbeddingProvider: Send + Sync {
    /// 批量向量化文本。
    fn embed(&self, texts: Vec<String>) -> MemoryFuture<'_, Result<Vec<Vec<f32>>, MemoryError>>;
}
