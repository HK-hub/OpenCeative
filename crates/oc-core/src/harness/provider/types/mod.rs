//! Provider 协议无关的请求、响应、事件与消息类型。
//!
//! 领域层只描述文本、reasoning 块、工具调用与结构化输出，不包含
//! 任何厂商 wire 字段；不透明 reasoning 字段（签名、密文、item id）
//! 通过 [`ReasoningBlock`] 原样透传，避免多轮工具调用丢失上下文。

mod message;
mod request;
mod stream;

pub use message::{
    ChatContentPart, ChatMessage, ChatRole, ImageDetail, ProviderToolCall, ReasoningBlock,
    ReasoningKind,
};
pub use request::{
    ChatRequest, ChatResponse, ProviderEvent, StructuredOutputSpec, TokenUsage, ToolDefinition,
};
pub use stream::{ProviderFuture, ProviderStream};
