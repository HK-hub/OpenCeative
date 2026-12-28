//! 压缩端口、策略、请求、结果与错误类型。

use std::future::Future;
use std::pin::Pin;

use oc_protocol::Compaction;

use crate::harness::execution::CancelToken;
use crate::harness::provider::{TokenUsage, ToolDefinition};

use super::trigger::CompactionReason;

/// 压缩端口异步结果类型。
pub type CompactionFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 压缩错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CompactionError {
    /// 摘要生成失败。
    #[error("压缩摘要生成失败：{0}")]
    Summary(String),
    /// 摘要为空。
    #[error("压缩模型返回了空摘要")]
    EmptySummary,
    /// 压缩被取消。
    #[error("压缩已取消")]
    Cancelled,
    /// 持久化失败。
    #[error("压缩存储失败：{0}")]
    Store(String),
}

/// 压缩策略参数。
#[derive(Debug, Clone)]
pub struct CompactionPolicy {
    /// 系统提示词，用于计算压缩前 token 估算与写入快照。
    pub system_prompt: String,
    /// 生成摘要使用的模型。
    pub model: String,
    /// 保留最近消息的 token 预算。
    pub keep_recent_tokens: u64,
    /// 传给摘要模型的最大字符数。
    pub max_input_chars: usize,
    /// 当前可用工具定义，用于估算 tokens_before。
    pub tools: Vec<ToolDefinition>,
}

/// 一次压缩请求。
#[derive(Debug, Clone)]
pub struct CompactionRequest {
    /// 目标会话。
    pub session_id: String,
    /// 本次压缩的触发原因。
    pub reason: CompactionReason,
    /// 额外压缩指引。
    pub instructions: Option<String>,
    /// 压缩策略。
    pub policy: CompactionPolicy,
}

/// 压缩结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactionOutcome {
    /// 追加的压缩记录。
    pub compaction: Compaction,
    /// 压缩前上下文 token 估算。
    pub tokens_before: u64,
    /// 摘要生成消耗的用量。
    pub summary_usage: TokenUsage,
}

/// 压缩引擎端口。
pub trait CompactionEngine: Send + Sync {
    /// 压缩指定会话；无需压缩时返回 `Ok(None)`。
    fn compact(
        &self,
        request: CompactionRequest,
        cancel: CancelToken,
    ) -> CompactionFuture<'_, Result<Option<CompactionOutcome>, CompactionError>>;
}
