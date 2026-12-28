//! 上下文组装请求与投影值对象。

use oc_protocol::{Compaction, MessageNode};

use crate::harness::memory::MemorySnippet;
use crate::harness::provider::{ChatMessage, ToolDefinition};

/// 一次上下文组装请求。
pub struct ContextRequest<'a> {
    /// 系统提示词。
    pub system_prompt: &'a str,
    /// 会话全部原始消息。
    pub messages: &'a [MessageNode],
    /// 最近一次压缩记录。
    pub compaction: Option<&'a Compaction>,
    /// 暴露给模型的工具声明。
    pub tools: &'a [ToolDefinition],
    /// 已召回的长期记忆片段（由 Driver 在组装前检索）。
    pub memory: &'a [MemorySnippet],
}

/// 组装后的模型上下文投影。
#[derive(Debug, Clone, PartialEq)]
pub struct ContextProjection {
    /// 投影后的消息序列。
    pub messages: Vec<ChatMessage>,
    /// 当前投影的 token 估算。
    pub estimated_tokens: u64,
}
