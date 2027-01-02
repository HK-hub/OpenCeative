//! Provider 请求、响应、事件与结构化输出类型。

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::super::error::ProviderError;
use super::super::metering::PromptCachePlan;
use super::message::{ChatMessage, ProviderToolCall, ReasoningBlock};

/// 结构化输出声明。
///
/// `schema` 使用 JSON Schema；`complete()` 会在 Provider 返回后再次
/// 解析并校验内容，不依赖上游“保证输出合法”的承诺。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StructuredOutputSpec {
    /// 输出 schema 名称；需要满足厂商的标识符限制。
    pub name: String,
    /// 可选说明，帮助模型理解输出用途。
    pub description: Option<String>,
    /// JSON Schema 定义。
    pub schema: Value,
    /// 是否要求厂商启用严格模式。
    pub strict: bool,
}

impl StructuredOutputSpec {
    /// 创建严格模式的结构化输出声明。
    pub fn strict(name: impl Into<String>, schema: Value) -> Self {
        Self {
            name: name.into(),
            description: None,
            schema,
            strict: true,
        }
    }

    /// 覆盖输出说明。
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// 校验名称与 schema 的基础合法性。
    pub fn validate(&self) -> Result<(), ProviderError> {
        let name = self.name.trim();
        if name.is_empty() || name.len() > 64 {
            return Err(ProviderError::InvalidRequest(
                "结构化输出名称必须为 1..=64 个字符".to_owned(),
            ));
        }
        if !name.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '_' || character == '-'
        }) {
            return Err(ProviderError::InvalidRequest(
                "结构化输出名称只能包含 ASCII 字母、数字、下划线与连字符".to_owned(),
            ));
        }
        if !self.schema.is_object() && !self.schema.is_boolean() {
            return Err(ProviderError::InvalidRequest(
                "结构化输出 schema 必须是 JSON 对象或布尔值".to_owned(),
            ));
        }
        Ok(())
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatRequest {
    /// 模型标识。
    pub model: String,
    /// 按时间顺序排列的消息历史。
    pub messages: Vec<ChatMessage>,
    /// 可用工具声明。
    pub tools: Vec<ToolDefinition>,
    /// 可选结构化输出声明。
    pub structured_output: Option<StructuredOutputSpec>,
    /// 可选的 Prompt Cache 计划；`None` 表示不发送缓存字段。
    pub prompt_cache: Option<PromptCachePlan>,
    /// 可选的单次请求输出 token 上限；`None` 表示使用 Provider 默认值。
    pub max_output_tokens: Option<u64>,
    /// 推理强度覆盖；`None` 表示由 Provider 使用模型默认值。
    pub reasoning_effort: Option<String>,
}

/// 统一后的 token 用量；cache read/write 是输入 token 内的 breakdown。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TokenUsage {
    /// 输入 token 总数，包含缓存读取与缓存写入。
    pub input_tokens: u64,
    /// 输出 token 数。
    pub output_tokens: u64,
    /// 从缓存读取的输入 token 数。
    pub cache_read_tokens: u64,
    /// 写入缓存的输入 token 数。
    pub cache_write_tokens: u64,
}

/// 模型一次完整响应；由统一事件流聚合而来。
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ChatResponse {
    /// 助手文本内容。
    pub content: Option<String>,
    /// 聚合后的 reasoning 块；顺序与 Provider 输出一致。
    pub reasoning: Vec<ReasoningBlock>,
    /// 工具调用列表；非空时本轮应进入工具执行。
    pub tool_calls: Vec<ProviderToolCall>,
    /// 模型报告的用量。
    pub usage: TokenUsage,
    /// 按请求 schema 解析并校验后的结构化结果。
    pub structured_output: Option<Value>,
    /// Provider 原始 finish/stop reason；恢复策略据此识别输出截断等语义。
    pub finish_reason: Option<String>,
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
    TextDelta {
        /// 文本片段。
        delta: String,
    },
    /// 推理块开始。
    ReasoningStarted {
        /// 推理块序号。
        index: usize,
        /// Provider item 标识。
        item_id: Option<String>,
    },
    /// 推理/思考增量。
    ReasoningDelta {
        /// 推理块序号。
        index: usize,
        /// 文本增量。
        delta: String,
    },
    /// 推理块完成；聚合与历史回传使用完整块。
    ReasoningCompleted {
        /// 推理块序号。
        index: usize,
        /// 完整 reasoning 块。
        block: ReasoningBlock,
    },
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
    UsageReported {
        /// 归一化 token 用量。
        usage: TokenUsage,
    },
    /// 响应完成。
    ResponseCompleted {
        /// 协议原始终止原因。
        finish_reason: Option<String>,
    },
}
