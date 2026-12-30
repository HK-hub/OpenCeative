//! 会话目标（Goal）协议 DTO。
//!
//! 每个会话最多一个目标；目标状态、预算与最近原因通过事件流与
//! `goal.*` RPC 对客户端可见。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// 会话目标状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GoalStatus {
    /// 进行中：turn 结束后允许自动续跑。
    Active,
    /// 已暂停：用户暂停、达到轮次/无进展阈值，或 turn 取消/失败自动暂停。
    Paused,
    /// 模型报告受阻：等待用户干预后恢复。
    Blocked,
    /// 目标已达成。
    Complete,
    /// token 预算耗尽：等待用户恢复并开启新预算窗口。
    BudgetLimited,
    /// 上游账户用量/配额耗尽：等待额度恢复或切换模型后恢复。
    UsageLimited,
}

impl GoalStatus {
    /// 稳定的数据库/事件字符串值。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Paused => "paused",
            Self::Blocked => "blocked",
            Self::Complete => "complete",
            Self::BudgetLimited => "budget_limited",
            Self::UsageLimited => "usage_limited",
        }
    }

    /// 从稳定字符串解析状态。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "active" => Some(Self::Active),
            "paused" => Some(Self::Paused),
            "blocked" => Some(Self::Blocked),
            "complete" => Some(Self::Complete),
            "budget_limited" => Some(Self::BudgetLimited),
            "usage_limited" => Some(Self::UsageLimited),
            _ => None,
        }
    }

    /// 是否为允许把目标恢复为 active 的状态。
    pub fn is_resumable(self) -> bool {
        matches!(
            self,
            Self::Paused | Self::Blocked | Self::BudgetLimited | Self::UsageLimited
        )
    }
}

/// 会话级目标记录。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionGoal {
    /// 目标唯一标识（UUID）。
    pub goal_id: String,
    /// 用户设定的目标描述。
    pub objective: String,
    /// 当前状态。
    pub status: GoalStatus,
    /// 当前激活窗口内已完成的目标轮数。
    pub turn_count: u32,
    /// 当前激活窗口的轮次上限。
    pub max_turns: u32,
    /// 可选的当前窗口 token 预算；`None` 表示不限制。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_budget: Option<u64>,
    /// 当前激活窗口累计消耗的 token。
    pub tokens_used: u64,
    /// 可选的当前窗口模型请求预算；`None` 表示不限制。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_budget: Option<u64>,
    /// 当前激活窗口累计模型请求数。
    pub requests_used: u64,
    /// 可选的当前窗口活跃时间预算（毫秒）；`None` 表示不限制。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_time_budget_ms: Option<u64>,
    /// 当前激活窗口累计活跃时间（毫秒）。
    pub active_time_ms: u64,
    /// 连续无进展轮数。
    pub no_progress_turns: u32,
    /// 乐观并发版本号；每次变更递增。
    pub revision: u64,
    /// 最近一次状态变更原因。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_reason: Option<String>,
    /// 创建时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
    /// 最近更新时间，UTC Unix 毫秒。
    pub updated_at_ms: u64,
}

/// `goal.get` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct GoalGetParams {
    /// 目标会话标识。
    pub session_id: String,
}

/// `goal.set` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct GoalSetParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// 调用方当前持有的 controller 租约 epoch。
    pub lease_epoch: u64,
    /// 目标描述；长度受 `goal.max_objective_chars` 约束。
    pub objective: String,
    /// 可选的轮次上限；省略时使用 `goal.max_turns`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_turns: Option<u32>,
    /// 可选的 token 预算；省略表示不限制。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_budget: Option<u64>,
    /// 可选的模型请求预算；省略表示不限制。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_budget: Option<u64>,
    /// 可选的活跃时间预算（毫秒）；省略表示不限制。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_time_budget_ms: Option<u64>,
}

/// `goal.pause` / `goal.resume` / `goal.clear` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct GoalControlParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// 调用方当前持有的 controller 租约 epoch。
    pub lease_epoch: u64,
}

/// 全部 `goal.*` RPC 的统一返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct GoalResult {
    /// 操作后的当前目标；目标不存在或已清除时为 `None`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<SessionGoal>,
    /// 本次调用是否实际改变了目标状态。
    pub changed: bool,
}
