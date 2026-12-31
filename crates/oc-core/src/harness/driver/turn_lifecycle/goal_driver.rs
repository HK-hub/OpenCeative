//! turn 结束后目标记账与续跑意图计算。

use oc_protocol::{Session, TurnResultStatus, TurnStartResult};

use crate::harness::error::HarnessError;
use crate::harness::goal::GoalTurnDecision;
use crate::harness::goal::{GoalTurnOutcome, GoalTurnRecord};
use crate::harness::provider::ProviderError;
use crate::harness::settings::HarnessSettings;

use super::super::state_machine::StateMachineAgentLoop;

/// 单轮 turn 执行结果与目标记账指标。
pub(in crate::harness::driver) struct SingleTurnOutcome {
    pub(in crate::harness::driver) result: Result<TurnStartResult, HarnessError>,
    pub(in crate::harness::driver) tokens_used: u64,
    pub(in crate::harness::driver) requests_used: u64,
    pub(in crate::harness::driver) active_time_ms: u64,
    pub(in crate::harness::driver) progress: bool,
}

impl StateMachineAgentLoop {
    /// 目标记账；返回 `None` 表示无需继续（禁用、无目标、记账失败或 Hook 阻断）。
    pub(in crate::harness::driver) async fn account_goal_turn(
        &self,
        session: &Session,
        settings: &HarnessSettings,
        outcome: &SingleTurnOutcome,
    ) -> Option<GoalTurnDecision> {
        if !settings.goal.enabled {
            return None;
        }
        let outcome_kind = match &outcome.result {
            Ok(result) => match result.status {
                TurnResultStatus::Completed => GoalTurnOutcome::Completed,
                TurnResultStatus::Cancelled => GoalTurnOutcome::Cancelled,
            },
            Err(HarnessError::HookBlocked { .. }) => return None,
            Err(HarnessError::Provider(ProviderError::UsageLimited(_))) => {
                GoalTurnOutcome::UsageLimited
            }
            Err(_) => GoalTurnOutcome::Failed,
        };
        let record = GoalTurnRecord {
            session_id: session.id.clone(),
            tokens_used: outcome.tokens_used,
            requests_used: outcome.requests_used,
            active_time_ms: outcome.active_time_ms,
            progress: outcome.progress,
            outcome: outcome_kind,
            settings: settings.goal,
        };
        match self.goals.record_turn(record).await {
            Ok(decision) => Some(decision),
            Err(error) => {
                tracing::warn!(
                    session_id = %session.id,
                    error = %error,
                    "会话目标记账失败，停止自动续跑"
                );
                None
            }
        }
    }
}
