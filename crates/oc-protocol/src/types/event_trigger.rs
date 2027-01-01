//! 事件触发任务 RPC DTO。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// 事件触发规则快照。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EventTriggerDto {
    /// 触发标识。
    pub id: String,
    /// 绑定会话。
    pub session_id: String,
    /// 显示名称。
    pub name: String,
    /// 规范 Hook 事件名。
    pub event_name: String,
    /// 触发时注入的提示词。
    pub prompt: String,
    /// 冷却时间（毫秒）。
    pub cooldown_ms: u64,
    /// 是否启用。
    pub enabled: bool,
    /// 最近一次触发时间。
    pub last_fired_at_ms: Option<u64>,
    /// 创建时间。
    pub created_at_ms: u64,
    /// 更新时间。
    pub updated_at_ms: u64,
}

/// 创建事件触发参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EventTriggerCreateParams {
    /// 绑定会话。
    pub session_id: String,
    /// 显示名称。
    #[serde(default)]
    pub name: Option<String>,
    /// 规范 Hook 事件名（如 `Stop`、`PostToolUseFailure`）。
    pub event_name: String,
    /// 触发时注入的提示词。
    pub prompt: String,
    /// 冷却时间（毫秒）；省略时默认 60000。
    #[serde(default)]
    pub cooldown_ms: Option<u64>,
    /// 是否启用；省略时 true。
    #[serde(default)]
    pub enabled: Option<bool>,
}

/// 创建事件触发结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EventTriggerCreateResult {
    /// 新建规则。
    pub trigger: EventTriggerDto,
}

/// 列出事件触发参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EventTriggerListParams {
    /// 目标会话。
    pub session_id: String,
}

/// 列出事件触发结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EventTriggerListResult {
    /// 规则列表。
    pub triggers: Vec<EventTriggerDto>,
}

/// 删除事件触发参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EventTriggerDeleteParams {
    /// 目标会话。
    pub session_id: String,
    /// 触发标识。
    pub trigger_id: String,
}

/// 删除事件触发结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EventTriggerDeleteResult {
    /// 是否删除。
    pub deleted: bool,
}
