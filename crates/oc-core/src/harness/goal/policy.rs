//! 默认续跑策略：模型报告 + 主机状态机与配置开关。

use super::ports::GoalContinuationPolicy;
use super::settings::GoalSettings;
use super::types::GoalTurnDecision;

/// 默认续跑策略：记账后目标仍为 `active` 且 `goal.enabled && goal.auto_continue` 时继续。
#[derive(Debug, Default, Clone, Copy)]
pub struct ModelReportedContinuationPolicy;

impl GoalContinuationPolicy for ModelReportedContinuationPolicy {
    fn should_continue(&self, decision: &GoalTurnDecision, settings: &GoalSettings) -> bool {
        decision.continue_goal && settings.enabled && settings.auto_continue
    }
}
