//! Token 估算、上下文片段与组装器端口。

use oc_protocol::MessageNode;

use crate::harness::provider::{ChatMessage, ToolDefinition};

use super::types::{ContextProjection, ContextRequest};

/// Token 估算端口。
pub trait TokenEstimator: Send + Sync {
    /// 估算纯文本 token 数。
    fn estimate_text(&self, text: &str) -> u64;
    /// 估算单条消息（含工具调用）token 数。
    fn estimate_message(&self, message: &MessageNode) -> u64;
    /// 估算工具声明列表 token 数。
    fn estimate_tools(&self, tools: &[ToolDefinition]) -> u64;
}

/// 上下文片段提供者端口；优先级数值越小越靠前。
pub trait ContextFragmentProvider: Send + Sync {
    /// 片段名称，用于诊断。
    fn name(&self) -> &'static str;
    /// 排序优先级。
    fn priority(&self) -> i32;
    /// 根据请求产出片段消息。
    fn provide(&self, request: &ContextRequest<'_>) -> Vec<ChatMessage>;
}

/// 上下文组装端口。
pub trait ContextAssembler: Send + Sync {
    /// 组装当前模型可见上下文。
    fn assemble(&self, request: &ContextRequest<'_>) -> ContextProjection;
    /// 估算当前上下文 token 数。
    fn estimate(&self, request: &ContextRequest<'_>) -> u64;
}
