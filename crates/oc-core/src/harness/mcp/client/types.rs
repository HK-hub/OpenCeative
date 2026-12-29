//! MCP 客户端侧数据类型：协议代际、连接信息、工具描述与调用结果。

use serde_json::Value;

use crate::harness::mcp::{McpClientCapabilities, McpHandshakeMode};

/// MCP 协议代际。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpProtocolEra {
    /// Legacy 握手协议（≤ 2025-11-25）。
    Legacy,
    /// 无状态 2026-07-28 协议。
    Stateless2026,
}

/// MCP 服务器声明的能力与目录变更通知标志。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct McpServerCapabilities {
    /// 是否提供工具。
    pub tools: bool,
    /// 工具列表变化是否发送通知。
    pub tools_list_changed: bool,
    /// 是否提供资源。
    pub resources: bool,
    /// 资源列表变化是否发送通知。
    pub resources_list_changed: bool,
    /// 是否提供提示词。
    pub prompts: bool,
    /// 提示词列表变化是否发送通知。
    pub prompts_list_changed: bool,
}

impl McpServerCapabilities {
    /// 从协商结果的能力 JSON 解析（camelCase 字段）。
    pub fn from_value(value: &Value) -> Self {
        let section = |name: &str| value.get(name).filter(|item| item.is_object());
        let list_changed = |name: &str| {
            value
                .get(name)
                .and_then(|item| item.get("listChanged"))
                .and_then(Value::as_bool)
                .unwrap_or(false)
        };
        Self {
            tools: section("tools").is_some(),
            tools_list_changed: list_changed("tools"),
            resources: section("resources").is_some(),
            resources_list_changed: list_changed("resources"),
            prompts: section("prompts").is_some(),
            prompts_list_changed: list_changed("prompts"),
        }
    }

    /// 是否声明了任一目录变化通知能力。
    pub fn any_list_changed(&self) -> bool {
        self.tools_list_changed || self.resources_list_changed || self.prompts_list_changed
    }
}

/// MCP 目录类别（用于缓存失效与变更通知）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpCatalogKind {
    /// 工具目录。
    Tools,
    /// 资源目录。
    Resources,
    /// 提示词目录。
    Prompts,
}

/// 目录变化通知接收端口。
pub trait McpCatalogChangeSink: Send + Sync {
    /// 接收一次目录变化通知（实现方负责缓存失效/刷新唤醒）。
    fn catalog_changed(&self, kind: McpCatalogKind);
}

/// 协商完成后的连接信息。
#[derive(Debug, Clone, PartialEq)]
pub struct McpConnectionInfo {
    /// 协议代际。
    pub era: McpProtocolEra,
    /// 协商后的协议版本字符串。
    pub protocol_version: String,
    /// 服务器能力声明。
    pub server_capabilities: Value,
    /// 类型化的服务器能力与目录变更通知标志。
    pub capabilities: McpServerCapabilities,
    /// 服务器信息（`name`/`version` 等）。
    pub server_info: Value,
    /// 服务器指令文本。
    pub instructions: Option<String>,
}

/// MCP 提供的静态资源描述。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpResourceDescriptor {
    /// 资源 URI。
    pub uri: String,
    /// 程序可读名称。
    pub name: String,
    /// 展示标题。
    pub title: Option<String>,
    /// 资源描述。
    pub description: Option<String>,
    /// MIME 类型。
    pub mime_type: Option<String>,
    /// 原始内容字节数（服务器声明时）。
    pub size: Option<u64>,
}

/// MCP 资源 URI 模板描述。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpResourceTemplateDescriptor {
    /// RFC 6570 URI 模板。
    pub uri_template: String,
    /// 模板名称。
    pub name: String,
    /// 展示标题。
    pub title: Option<String>,
    /// 模板描述。
    pub description: Option<String>,
    /// 统一 MIME 类型。
    pub mime_type: Option<String>,
}

/// 单个资源读取结果内容。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpResourceContent {
    /// 文本内容；超限时截断并标注。
    Text {
        /// 内容 URI。
        uri: String,
        /// MIME 类型。
        mime_type: Option<String>,
        /// 文本内容（可能按上限截断）。
        text: String,
        /// 是否发生截断。
        truncated: bool,
        /// 原始文本字节数。
        original_bytes: usize,
    },
    /// 二进制内容仅暴露元数据，不内联 base64。
    Blob {
        /// 内容 URI。
        uri: String,
        /// MIME 类型。
        mime_type: Option<String>,
        /// 解码后的字节数。
        size_bytes: usize,
    },
}

/// 一次资源读取结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpResourceReadResult {
    /// 资源内容列表。
    pub contents: Vec<McpResourceContent>,
}

/// MCP 提示词参数描述。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpPromptArgument {
    /// 参数名。
    pub name: String,
    /// 参数描述。
    pub description: Option<String>,
    /// 是否必填。
    pub required: bool,
}

/// MCP 提示词模板描述。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpPromptDescriptor {
    /// 提示词名称。
    pub name: String,
    /// 展示标题。
    pub title: Option<String>,
    /// 描述。
    pub description: Option<String>,
    /// 参数列表。
    pub arguments: Vec<McpPromptArgument>,
}

/// 渲染后的提示词消息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpPromptMessage {
    /// 消息角色（user/assistant）。
    pub role: String,
    /// 文本内容或非文本占位说明。
    pub content: String,
}

/// 一次提示词获取结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpPromptResult {
    /// 描述。
    pub description: Option<String>,
    /// 消息列表。
    pub messages: Vec<McpPromptMessage>,
}

/// MCP 提供的工具描述。
#[derive(Debug, Clone, PartialEq)]
pub struct McpToolDescriptor {
    /// 服务器内工具原名。
    pub name: String,
    /// 工具描述。
    pub description: String,
    /// 参数 JSON Schema。
    pub input_schema: Value,
}

/// 一次 MCP 工具调用结果。
#[derive(Debug, Clone, PartialEq)]
pub struct McpToolCallResult {
    /// 合并后的文本内容或结构化内容 JSON。
    pub content: String,
    /// 服务器是否标记调用失败。
    pub is_error: bool,
    /// 原始响应，便于诊断与审计。
    pub raw: Value,
}

/// 会话连接参数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpSessionOptions {
    /// 协议模式。
    pub handshake: McpHandshakeMode,
    /// 客户端名称。
    pub client_name: String,
    /// 客户端版本。
    pub client_version: String,
    /// 握手与请求超时（毫秒）。
    pub timeout_ms: u64,
    /// 列表分页上限。
    pub max_list_pages: usize,
    /// 文本资源读取上限（字节）。
    pub resource_max_bytes: usize,
    /// 是否订阅目录变化通知。
    pub auto_refresh: bool,
    /// 客户端能力声明（sampling/elicitation/tasks）。
    pub client_capabilities: McpClientCapabilities,
}
