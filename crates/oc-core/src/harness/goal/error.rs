//! Goal 子系统错误与设置校验错误。

use crate::domain::error::StoreError;

use super::constants::{
    MAX_GOAL_ACTIVE_TIME_BUDGET_MS, MAX_GOAL_BLOCKED_AFTER_TURNS, MAX_GOAL_MAX_OBJECTIVE_CHARS,
    MAX_GOAL_NO_PROGRESS_TURNS, MAX_GOAL_REQUEST_BUDGET, MAX_GOAL_TURNS,
    MIN_GOAL_MAX_OBJECTIVE_CHARS, MIN_GOAL_TURNS,
};

/// 会话目标设置校验失败原因。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GoalSettingsError {
    /// 默认轮次上限越界。
    #[error("goal.max_turns 必须在 {MIN_GOAL_TURNS}..={MAX_GOAL_TURNS} 之间")]
    InvalidMaxTurns,
    /// 目标描述长度上限越界。
    #[error(
        "goal.max_objective_chars 必须在 {MIN_GOAL_MAX_OBJECTIVE_CHARS}..={MAX_GOAL_MAX_OBJECTIVE_CHARS} 之间"
    )]
    InvalidMaxObjectiveChars,
    /// blocked 轮次门槛越界。
    #[error("goal.blocked_after_turns 必须在 1..={MAX_GOAL_BLOCKED_AFTER_TURNS} 之间")]
    InvalidBlockedAfterTurns,
    /// 无进展阈值越界。
    #[error("goal.no_progress_turns 必须在 1..={MAX_GOAL_NO_PROGRESS_TURNS} 之间")]
    InvalidNoProgressTurns,
    /// 默认请求预算越界。
    #[error("goal.max_requests 必须在 0..={MAX_GOAL_REQUEST_BUDGET} 之间")]
    InvalidMaxRequests,
    /// 默认活跃时间预算越界。
    #[error("goal.max_active_time_ms 必须在 0..={MAX_GOAL_ACTIVE_TIME_BUDGET_MS} 之间")]
    InvalidMaxActiveTime,
}

/// 目标领域操作错误。
#[derive(Debug, thiserror::Error)]
pub enum GoalError {
    /// 存储层失败。
    #[error("目标存储错误：{0}")]
    Store(#[from] StoreError),
    /// 目标不存在。
    #[error("目标不存在")]
    NotFound,
    /// 目标子系统已禁用。
    #[error("目标子系统已禁用")]
    Disabled,
    /// 目标描述不合法。
    #[error("目标描述无效：{0}")]
    InvalidObjective(String),
    /// 参数不合法。
    #[error("目标参数无效：{0}")]
    InvalidArguments(String),
    /// 并发版本冲突。
    #[error("目标并发冲突：{0}")]
    Conflict(String),
    /// 已存在未完成目标，禁止创建新目标。
    #[error("已有未完成的目标（状态 {0}），需先完成或清除")]
    AlreadyActive(String),
    /// 状态迁移不被允许。
    #[error("目标状态 {from} 不允许执行该操作（目标状态 {to}）")]
    InvalidTransition {
        /// 当前状态。
        from: &'static str,
        /// 期望目标状态。
        to: &'static str,
    },
    /// blocked 报告早于轮次门槛。
    #[error("目标仅执行 {turns} 轮，至少需要 {required} 轮后才能报告 blocked")]
    BlockedTooEarly {
        /// 当前已执行轮数。
        turns: u32,
        /// 配置门槛。
        required: u32,
    },
    /// 独立 judge 调用或解析失败。
    #[error("目标 judge 失败：{0}")]
    Judge(String),
    /// 独立 judge 拒绝模型报告的完成。
    #[error("目标完成判定未通过：{0}")]
    JudgeRejected(String),
}
