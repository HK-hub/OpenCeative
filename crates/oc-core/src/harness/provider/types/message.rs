//! Provider 协议无关的消息内容、角色、工具调用与 reasoning 块类型。

use serde::{Deserialize, Serialize};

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
