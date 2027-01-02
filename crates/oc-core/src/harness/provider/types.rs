//! Provider 协议无关的请求、响应、事件与消息类型。
//!
//! 领域层只描述文本、reasoning 块、工具调用与结构化输出，不包含
//! 任何厂商 wire 字段；不透明 reasoning 字段（签名、密文、item id）
//! 通过 [`ReasoningBlock`] 原样透传，避免多轮工具调用丢失上下文。

use std::future::Future;
use std::pin::Pin;

use futures_util::Stream;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::error::ProviderError;
use super::metering::PromptCachePlan;

/// 图片细节级别；对应 OpenAI `detail` 字段。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageDetail {
    /// 由 Provider 自动决定。
    Auto,
    /// 低分辨率概览。
    Low,
    /// 高分辨率分析。
    High,
}

/// 协议无关的消息内容块。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ChatContentPart {
    /// 文本块。
    Text {
        /// 文本内容。
        text: String,
    },
    /// 图片块；`url` 可以是 https URL 或 `data:` URL。
    Image {
        /// 图片地址。
        url: String,
        /// 可选细节级别。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<ImageDetail>,
    },
    /// 文件块；内容以 base64 内联，避免客户端向 Provider 暴露本地路径。
    File {
        /// 文件名；可选。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        /// MIME 类型。
        mime_type: String,
        /// Base64 编码内容。
        data_base64: String,
    },
}

impl ChatContentPart {
    /// 创建文本块。
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text { text: text.into() }
    }

    /// 创建图片块。
    pub fn image(url: impl Into<String>, detail: Option<ImageDetail>) -> Self {
        Self::Image {
            url: url.into(),
            detail,
        }
    }
}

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

/// Reasoning 块的可见性类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReasoningKind {
    /// 可见思考/摘要文本。
    Text,
    /// 厂商脱敏后的不透明 thinking 块。
    Redacted,
}

/// 可跨轮透传的 reasoning 块。
///
/// `signature`、`encrypted_content` 与 `provider_item_id` 属于 Provider
/// 私有状态，只允许原样持久化和回传，禁止在业务逻辑中改写。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReasoningBlock {
    /// 块类别。
    pub kind: ReasoningKind,
    /// 可见文本；脱敏块为空。
    pub text: String,
    /// Anthropic thinking 签名。
    pub signature: Option<String>,
    /// OpenAI Responses `encrypted_content` 或 Anthropic redacted data。
    pub encrypted_content: Option<String>,
    /// Provider 分配的 reasoning item 标识。
    pub provider_item_id: Option<String>,
}

impl ReasoningBlock {
    /// 创建普通文本 reasoning 块。
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            kind: ReasoningKind::Text,
            text: text.into(),
            signature: None,
            encrypted_content: None,
            provider_item_id: None,
        }
    }

    /// 创建厂商脱敏的不透明 reasoning 块。
    pub fn redacted(data: impl Into<String>) -> Self {
        Self {
            kind: ReasoningKind::Redacted,
            text: String::new(),
            signature: None,
            encrypted_content: Some(data.into()),
            provider_item_id: None,
        }
    }

    /// 设置 thinking 签名。
    pub fn with_signature(mut self, signature: impl Into<String>) -> Self {
        self.signature = Some(signature.into());
        self
    }

    /// 设置加密/脱敏载荷。
    pub fn with_encrypted_content(mut self, encrypted_content: impl Into<String>) -> Self {
        self.encrypted_content = Some(encrypted_content.into());
        self
    }

    /// 设置 Provider item 标识。
    pub fn with_provider_item_id(mut self, item_id: impl Into<String>) -> Self {
        self.provider_item_id = Some(item_id.into());
        self
    }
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
    /// 有序内容块；仅工具调用/空回复消息时可为空。
    pub content: Vec<ChatContentPart>,
    /// 助手消息携带的工具调用。
    pub tool_calls: Vec<ProviderToolCall>,
    /// 工具结果消息关联的调用标识。
    pub tool_call_id: Option<String>,
    /// 助手消息携带的 reasoning 块，用于跨轮原样透传。
    pub reasoning: Vec<ReasoningBlock>,
}

impl ChatMessage {
    /// 创建系统消息。
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: ChatRole::System,
            content: vec![ChatContentPart::text(content)],
            tool_calls: Vec::new(),
            tool_call_id: None,
            reasoning: Vec::new(),
        }
    }

    /// 创建用户消息。
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: ChatRole::User,
            content: vec![ChatContentPart::text(content)],
            tool_calls: Vec::new(),
            tool_call_id: None,
            reasoning: Vec::new(),
        }
    }

    /// 创建助手消息。
    pub fn assistant(content: Option<String>, tool_calls: Vec<ProviderToolCall>) -> Self {
        Self {
            role: ChatRole::Assistant,
            content: content
                .map(|text| vec![ChatContentPart::text(text)])
                .unwrap_or_default(),
            tool_calls,
            tool_call_id: None,
            reasoning: Vec::new(),
        }
    }

    /// 创建携带 reasoning 历史的助手消息。
    pub fn assistant_with_reasoning(
        content: Option<String>,
        tool_calls: Vec<ProviderToolCall>,
        reasoning: Vec<ReasoningBlock>,
    ) -> Self {
        Self {
            role: ChatRole::Assistant,
            content: content
                .map(|text| vec![ChatContentPart::text(text)])
                .unwrap_or_default(),
            tool_calls,
            tool_call_id: None,
            reasoning,
        }
    }

    /// 创建工具结果消息。
    pub fn tool(tool_call_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: ChatRole::Tool,
            content: vec![ChatContentPart::text(content)],
            tool_calls: Vec::new(),
            tool_call_id: Some(tool_call_id.into()),
            reasoning: Vec::new(),
        }
    }

    /// 创建带有序多模态内容块的工具结果消息（供工具返回图片/文档）。
    pub fn tool_parts(tool_call_id: impl Into<String>, content: Vec<ChatContentPart>) -> Self {
        Self {
            role: ChatRole::Tool,
            content,
            tool_calls: Vec::new(),
            tool_call_id: Some(tool_call_id.into()),
            reasoning: Vec::new(),
        }
    }

    /// 创建带有序多模态内容块的用户消息。
    pub fn user_parts(parts: Vec<ChatContentPart>) -> Self {
        Self {
            role: ChatRole::User,
            content: parts,
            tool_calls: Vec::new(),
            tool_call_id: None,
            reasoning: Vec::new(),
        }
    }

    /// 返回拼接后的文本内容；没有任何文本块时返回 `None`。
    pub fn text(&self) -> Option<String> {
        let mut found = false;
        let mut output = String::new();
        for part in &self.content {
            if let ChatContentPart::Text { text } = part {
                found = true;
                output.push_str(text);
            }
        }
        found.then_some(output)
    }

    /// 返回文本内容的宽松视图（无文本时为空字符串）。
    pub fn text_lossy(&self) -> String {
        self.text().unwrap_or_default()
    }

    /// 是否包含图片块。
    pub fn has_image(&self) -> bool {
        self.content
            .iter()
            .any(|part| matches!(part, ChatContentPart::Image { .. }))
    }

    /// 是否包含文件块。
    pub fn has_file(&self) -> bool {
        self.content
            .iter()
            .any(|part| matches!(part, ChatContentPart::File { .. }))
    }

    /// 拼接助手消息中的可见 reasoning 文本；供兼容字段回传使用。
    pub fn reasoning_text(&self) -> Option<String> {
        let mut text = String::new();
        for block in &self.reasoning {
            if block.kind == ReasoningKind::Text && !block.text.is_empty() {
                text.push_str(&block.text);
            }
        }
        (!text.is_empty()).then_some(text)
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
