//! Goal 子系统运行设置与校验。

use serde::{Deserialize, Serialize};

use super::constants::{
    DEFAULT_GOAL_BLOCKED_AFTER_TURNS, DEFAULT_GOAL_MAX_OBJECTIVE_CHARS, DEFAULT_GOAL_MAX_TURNS,
    DEFAULT_GOAL_NO_PROGRESS_TURNS, MAX_GOAL_ACTIVE_TIME_BUDGET_MS, MAX_GOAL_BLOCKED_AFTER_TURNS,
    MAX_GOAL_MAX_OBJECTIVE_CHARS, MAX_GOAL_NO_PROGRESS_TURNS, MAX_GOAL_REQUEST_BUDGET,
    MAX_GOAL_TURNS, MIN_GOAL_MAX_OBJECTIVE_CHARS, MIN_GOAL_TURNS,
};
use super::error::GoalSettingsError;

/// 会话目标运行设置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoalSettings {
    /// 是否启用目标工具、上下文注入与自动续跑。
    pub enabled: bool,
    /// active 目标在 turn 结束后是否自动续跑。
    pub auto_continue: bool,
    /// 新建目标的默认轮次上限。
    pub max_turns: u32,
    /// 目标描述允许的最大字符数。
    pub max_objective_chars: usize,
    /// 模型报告 blocked 所需的最少目标轮数。
    pub blocked_after_turns: u32,
    /// 连续无进展轮数暂停阈值。
    pub no_progress_turns: u32,
    /// 新目标默认模型请求预算；0 表示不限制。
    pub max_requests: u64,
    /// 新目标默认活跃时间预算（毫秒）；0 表示不限制。
    pub max_active_time_ms: u64,
}

impl Default for GoalSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            auto_continue: true,
            max_turns: DEFAULT_GOAL_MAX_TURNS,
            max_objective_chars: DEFAULT_GOAL_MAX_OBJECTIVE_CHARS,
            blocked_after_turns: DEFAULT_GOAL_BLOCKED_AFTER_TURNS,
            no_progress_turns: DEFAULT_GOAL_NO_PROGRESS_TURNS,
            max_requests: 0,
            max_active_time_ms: 0,
        }
    }
}

impl GoalSettings {
    /// 校验范围约束。
    pub fn validate(&self) -> Result<(), GoalSettingsError> {
        if !(MIN_GOAL_TURNS..=MAX_GOAL_TURNS).contains(&self.max_turns) {
            return Err(GoalSettingsError::InvalidMaxTurns);
        }
        if !(MIN_GOAL_MAX_OBJECTIVE_CHARS..=MAX_GOAL_MAX_OBJECTIVE_CHARS)
            .contains(&self.max_objective_chars)
        {
            return Err(GoalSettingsError::InvalidMaxObjectiveChars);
        }
        if self.blocked_after_turns == 0 || self.blocked_after_turns > MAX_GOAL_BLOCKED_AFTER_TURNS
        {
            return Err(GoalSettingsError::InvalidBlockedAfterTurns);
        }
        if self.no_progress_turns == 0 || self.no_progress_turns > MAX_GOAL_NO_PROGRESS_TURNS {
            return Err(GoalSettingsError::InvalidNoProgressTurns);
        }
        if self.max_requests > MAX_GOAL_REQUEST_BUDGET {
            return Err(GoalSettingsError::InvalidMaxRequests);
        }
        if self.max_active_time_ms > MAX_GOAL_ACTIVE_TIME_BUDGET_MS {
            return Err(GoalSettingsError::InvalidMaxActiveTime);
        }
        Ok(())
    }
}
