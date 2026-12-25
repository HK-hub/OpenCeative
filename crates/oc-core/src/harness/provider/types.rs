//! Provider 协议无关的请求、响应、事件与消息类型。

use std::future::Future;
use std::pin::Pin;

use futures_util::Stream;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::error::ProviderError;

/// Provider 异步调用返回的 boxed future。
pub type ProviderFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 统一 Provider 事件流；流内错误与事件共用同一通道，避免伪造完成。
pub type ProviderStream = Pin<Box<dyn Stream<Item = Result<ProviderEvent, ProviderError>> + Send>>;

/// 与 Provider 协议解耦的消息角色。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatRole {
    /// 系统提示。
    System,
    /// 用户输入。
    User,
    /// 助手消息。
    Assistant,
    /// 工具结果。
    Tool,
}

/// Provider 返回的工具调用声明。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderToolCall {
    /// Provider 分配的调用标识。
    pub id: String,
    /// 工具名称。
    pub name: String,
    /// 原始 JSON 参数文本。
    pub arguments: String,
}

/// 发送给 Provider 的规范化聊天消息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessage {
    /// 消息角色。
    pub role: ChatRole,
    /// 文本内容；仅工具调用消息时可为 `None`。
    pub content: Option<String>,
    /// 助手消息携带的工具调用。
    pub tool_calls: Vec<ProviderToolCall>,
    /// 工具结果消息关联的调用标识。
    pub tool_call_id: Option<String>,
}

impl ChatMessage {
    /// 创建系统消息。
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: ChatRole::System,
            content: Some(content.into()),
            tool_calls: Vec::new(),
            tool_call_id: None,
        }
    }

    /// 创建用户消息。
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: ChatRole::User,
            content: Some(content.into()),
            tool_calls: Vec::new(),
            tool_call_id: None,
        }
    }

    /// 创建助手消息。
    pub fn assistant(content: Option<String>, tool_calls: Vec<ProviderToolCall>) -> Self {
        Self {
            role: ChatRole::Assistant,
            content,
            tool_calls,
            tool_call_id: None,
        }
    }

    /// 创建工具结果消息。
    pub fn tool(tool_call_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: ChatRole::Tool,
            content: Some(content.into()),
            tool_calls: Vec::new(),
            tool_call_id: Some(tool_call_id.into()),
        }
    }
}

/// 暴露给模型的工具声明。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolDefinition {
    /// 工具名称。
    pub name: String,
    /// 工具用途描述。
    pub description: String,
    /// JSON Schema 参数定义。
    pub parameters: Value,
}

/// 一次模型请求。
#[derive(Debug, Clone, PartialEq)]
pub struct ChatRequest {
    /// 模型标识。
    pub model: String,
    /// 按时间顺序排列的消息历史。
    pub messages: Vec<ChatMessage>,
    /// 可用工具声明。
    pub tools: Vec<ToolDefinition>,
}

/// 统一后的 token 用量。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TokenUsage {
    /// 输入 token 数。
    pub input_tokens: u64,
    /// 输出 token 数。
    pub output_tokens: u64,
}

/// 模型一次完整响应；由统一事件流聚合而来。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ChatResponse {
    /// 助手文本内容。
    pub content: Option<String>,
    /// 工具调用列表；非空时本轮应进入工具执行。
    pub tool_calls: Vec<ProviderToolCall>,
    /// 模型报告的用量。
    pub usage: TokenUsage,
}

/// 统一 Provider 事件。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProviderEvent {
    /// 响应开始，携带实际使用的模型。
    ResponseStarted {
        /// 模型标识。
        model: String,
    },
    /// 文本增量。
    TextDelta(String),
    /// 推理/思考增量。
    ReasoningDelta(String),
    /// 工具调用开始。
    ToolCallStarted {
        /// 工具调用序号。
        index: usize,
        /// Provider 调用标识。
        id: String,
        /// 工具名称。
        name: String,
    },
    /// 工具参数增量。
    ToolCallDelta {
        /// 工具调用序号。
        index: usize,
        /// 参数 JSON 片段。
        arguments_delta: String,
    },
    /// 工具调用完成，参数已拼接完整。
    ToolCallCompleted {
        /// 工具调用序号。
        index: usize,
        /// 完整调用内容。
        call: ProviderToolCall,
    },
    /// 用量报告。
    UsageReported(TokenUsage),
    /// 响应完成。
    ResponseCompleted {
        /// 协议原始终止原因。
        finish_reason: Option<String>,
    },
}
