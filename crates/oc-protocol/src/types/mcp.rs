//! MCP 交互式 Elicitation 协议 DTO。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 挂起中的 MCP Elicitation 请求。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct McpElicitationDto {
    /// 请求标识。
    pub id: String,
    /// 展示给用户的提示。
    pub message: String,
    /// 表单模式 schema。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<Value>,
    /// URL 模式地址。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// 创建时间（UTC Unix 毫秒）。
    pub created_at_ms: u64,
    /// 过期时间（UTC Unix 毫秒）。
    pub expires_at_ms: u64,
}

/// `mcp.elicitation.list` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct McpElicitationListResult {
    /// 挂起请求列表。
    pub pending: Vec<McpElicitationDto>,
}

/// Elicitation 用户动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum McpElicitationActionDto {
    /// 接受并回传数据。
    Accept,
    /// 拒绝。
    Decline,
    /// 取消。
    Cancel,
}

/// `mcp.elicitation.respond` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct McpElicitationRespondParams {
    /// 请求标识。
    pub id: String,
    /// 用户动作。
    pub action: McpElicitationActionDto,
    /// 接受时回传的数据。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<Value>,
}

/// `mcp.elicitation.respond` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct McpElicitationRespondResult {
    /// 是否匹配到挂起请求并完成投递。
    pub handled: bool,
}
