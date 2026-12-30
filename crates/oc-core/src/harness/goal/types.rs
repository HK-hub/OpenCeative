//! Goal 子系统请求与记账结果类型。

use oc_protocol::{GoalStatus, SessionGoal};

use super::settings::GoalSettings;

/// 创建/替换目标的请求（用户 RPC 或模型工具共用）。
#[derive(Debug, Clone)]
pub struct GoalSetRequest {
    /// 目标会话。
    pub session_id: String,
    /// 目标描述原文（由服务层校验与去除首尾空白）。
    pub objective: String,
    /// 可选轮次上限；省略使用 `settings.max_turns`。
    pub max_turns: Option<u32>,
    /// 可选 token 预算。
    pub token_budget: Option<u64>,
    /// 可选模型请求预算。
    pub request_budget: Option<u64>,
    /// 可选活跃时间预算（毫秒）。
    pub active_time_budget_ms: Option<u64>,
    /// 生效的 Goal 设置。
    pub settings: GoalSettings,
}

/// 模型工具提交的状态更新请求。
#[derive(Debug, Clone)]
pub struct GoalAgentUpdateRequest {
    /// 目标会话。
    pub session_id: String,
    /// 目标状态（仅 `Complete | Blocked | Paused`）。
    pub status: GoalStatus,
    /// 可选原因。
    pub reason: Option<String>,
    /// 生效的 Goal 设置。
    pub settings: GoalSettings,
}

/// 单轮 turn 的最终结果分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoalTurnOutcome {
    /// 正常完成。
    Completed,
    /// 失败（Provider/工具/预算等错误）。
    Failed,
    /// 被取消。
    Cancelled,
    /// 上游账户用量/配额耗尽。
    UsageLimited,
}

/// 一轮目标 turn 结束后的记账输入。
#[derive(Debug, Clone)]
pub struct GoalTurnRecord {
    /// 目标会话。
    pub session_id: String,
    /// 本轮消耗的 token。
    pub tokens_used: u64,
    /// 本轮模型请求数。
    pub requests_used: u64,
    /// 本轮活跃时间（毫秒）。
    pub active_time_ms: u64,
    /// 本轮是否产生进展（执行过非 `get_goal` 工具）。
    pub progress: bool,
    /// 本轮结果分类。
    pub outcome: GoalTurnOutcome,
    /// 生效的 Goal 设置。
    pub settings: GoalSettings,
}

/// 记账后的目标与续跑意图。
#[derive(Debug, Clone)]
pub struct GoalTurnDecision {
    /// 记账后的目标；会话无目标时为 `None`。
    pub goal: Option<SessionGoal>,
    /// 目标本身是否仍希望继续下一轮（状态为 `active`）。
    pub continue_goal: bool,
}
