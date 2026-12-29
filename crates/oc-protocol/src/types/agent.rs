//! Agent 状态机步骤、插件能力包与会话消息 DTO。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::tool::ToolTicket;

/// 纯 `AgentRun` 状态机输出的决策步骤。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentRunStep {
    /// Driver 应执行指定序号的模型调用。
    CallModel {
        /// 本次 run 内从 1 开始的模型调用序号。
        step: u32,
    },
    /// Driver 应执行这一批精确授权的工具调用。
    CallTools {
        /// 本批工具调用对应的 ticket。
        tickets: Vec<ToolTicket>,
    },
    /// 运行完成，不再允许新的模型或工具调用。
    Done {
        /// 返回给用户的最终助手回复。
        final_response: String,
    },
}

/// 编译期插件提供的声明式能力包。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ModeCapabilityPack {
    /// 稳定能力包标识，例如 `code`。
    pub id: String,
    /// 能力包版本。
    pub version: String,
    /// 支持工作流的可读说明。
    pub description: String,
    /// 该能力包暴露的内置或插件工具名称。
    pub tool_names: Vec<String>,
    /// 客户端可选的 UI surface 标识。
    pub ui_surface: Option<String>,
}

/// `mode.list` 返回的可用模式集合。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ModeListResult {
    /// 按稳定顺序排列的模式能力包。
    pub modes: Vec<ModeCapabilityPack>,
}

/// 可供会话选择的 Agent Profile 描述。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AgentProfileDescriptor {
    /// 稳定画像标识。
    pub id: String,
    /// Agent 种类（当前为 `react`）。
    pub kind: String,
    /// 展示名称。
    pub name: String,
    /// 用途说明。
    pub description: String,
    /// 工具白名单；`None` 表示不限制。
    pub allowed_tools: Option<Vec<String>>,
    /// 是否携带独立系统提示词覆盖。
    pub has_system_prompt: bool,
}

/// `agent.list` 返回的可用 Agent Profile 集合。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AgentListResult {
    /// 按稳定标识排序的画像列表。
    pub agents: Vec<AgentProfileDescriptor>,
}

/// 编译期插件的身份与版本元数据。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PluginDescriptor {
    /// 唯一插件标识。
    pub id: String,
    /// 插件版本。
    pub version: String,
    /// 插件用途说明。
    pub description: String,
}

/// 会话消息角色。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MessageRole {
    /// 系统提示消息。
    System,
    /// 用户输入消息。
    User,
    /// 助手回复消息。
    Assistant,
    /// 工具执行结果消息。
    Tool,
}

/// 消息中 reasoning 块的类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MessageReasoningKind {
    /// 可见思考或摘要文本。
    Text,
    /// 厂商脱敏后的不透明 thinking 块。
    Redacted,
}

/// 可持久化的 Provider reasoning 块。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MessageReasoningBlock {
    /// 块类别。
    pub kind: MessageReasoningKind,
    /// 可见文本；脱敏块为空。
    pub text: String,
    /// Anthropic thinking 签名。
    pub signature: Option<String>,
    /// OpenAI Responses encrypted_content 或 Anthropic redacted data。
    pub encrypted_content: Option<String>,
    /// Provider 分配的 reasoning item 标识。
    pub provider_item_id: Option<String>,
}

/// Provider 协议无关的工具调用声明。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ToolCallSpec {
    /// Provider 返回的调用标识，用于关联工具结果消息。
    pub id: String,
    /// 工具名称。
    pub name: String,
    /// 原始 JSON 参数字符串，执行前必须校验。
    pub arguments: String,
}

/// 持久化的会话消息节点。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MessageNode {
    /// 稳定消息标识。
    pub id: String,
    /// 消息所属会话。
    pub session_id: String,
    /// 父消息标识；线性会话时为上一条消息。
    pub parent_id: Option<String>,
    /// 消息角色。
    pub role: MessageRole,
    /// 文本内容。
    pub content: String,
    /// 助手消息携带的 reasoning 历史，用于跨轮透传。
    pub reasoning: Vec<MessageReasoningBlock>,
    /// 助手消息中的工具调用声明。
    pub tool_calls: Vec<ToolCallSpec>,
    /// 工具结果消息关联的工具调用标识。
    pub tool_call_id: Option<String>,
    /// 创建时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
}
