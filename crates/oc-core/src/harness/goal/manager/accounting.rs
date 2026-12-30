//! turn 结束记账：轮次/token/无进展统计与自动状态迁移。

use oc_protocol::{GoalStatus, SessionGoal};

use crate::domain::error::StoreError;

use super::super::constants::{
    REASON_BUDGET_ACTIVE_TIME, REASON_BUDGET_REQUESTS, REASON_BUDGET_TOKEN, REASON_CANCELLED,
    REASON_MAX_TURNS, REASON_NO_PROGRESS, REASON_TURN_FAILED, REASON_USAGE_LIMITED,
};
use super::super::error::GoalError;
use super::super::types::{GoalTurnDecision, GoalTurnOutcome, GoalTurnRecord};
use super::DefaultGoalManager;

impl DefaultGoalManager {
    pub(super) async fn record_turn_inner(
        &self,
        request: GoalTurnRecord,
    ) -> Result<GoalTurnDecision, GoalError> {
        let Some(goal) = self.repository.get(&request.session_id).await? else {
            return Ok(GoalTurnDecision {
                goal: None,
                continue_goal: false,
            });
        };
        if goal.status != GoalStatus::Active {
            return Ok(GoalTurnDecision {
                goal: Some(goal),
                continue_goal: false,
            });
        }
        let updated = apply_turn_usage(&goal, &request, self.clock.now_ms());
        let saved = self
            .repository
            .update(&request.session_id, goal.revision, updated)
            .await
            .map_err(|error| match error {
                StoreError::NotFound(message) => GoalError::Conflict(message),
                other => GoalError::Store(other),
            })?;
        Ok(GoalTurnDecision {
            continue_goal: saved.status == GoalStatus::Active,
            goal: Some(saved),
        })
    }
}

/// 纯规则：根据本轮用量/进展/结果推导新的目标状态与原因。
fn apply_turn_usage(goal: &SessionGoal, request: &GoalTurnRecord, now_ms: u64) -> SessionGoal {
    let turn_count = goal.turn_count.saturating_add(1);
    let tokens_used = goal.tokens_used.saturating_add(request.tokens_used);
    let requests_used = goal.requests_used.saturating_add(request.requests_used);
    let active_time_ms = goal.active_time_ms.saturating_add(request.active_time_ms);
    let no_progress_turns = if request.progress {
        0
    } else {
        goal.no_progress_turns.saturating_add(1)
    };
    let (status, reason) = match request.outcome {
        GoalTurnOutcome::Cancelled => (GoalStatus::Paused, Some(REASON_CANCELLED.to_owned())),
        GoalTurnOutcome::Failed => (GoalStatus::Paused, Some(REASON_TURN_FAILED.to_owned())),
        GoalTurnOutcome::UsageLimited => (
            GoalStatus::UsageLimited,
            Some(REASON_USAGE_LIMITED.to_owned()),
        ),
        GoalTurnOutcome::Completed => {
            if goal
                .token_budget
                .is_some_and(|budget| tokens_used >= budget)
            {
                (
                    GoalStatus::BudgetLimited,
                    Some(REASON_BUDGET_TOKEN.to_owned()),
                )
            } else if goal
                .request_budget
                .is_some_and(|budget| requests_used >= budget)
            {
                (
                    GoalStatus::BudgetLimited,
                    Some(REASON_BUDGET_REQUESTS.to_owned()),
                )
            } else if goal
                .active_time_budget_ms
                .is_some_and(|budget| active_time_ms >= budget)
            {
                (
                    GoalStatus::BudgetLimited,
                    Some(REASON_BUDGET_ACTIVE_TIME.to_owned()),
                )
            } else if turn_count >= goal.max_turns {
                (GoalStatus::Paused, Some(REASON_MAX_TURNS.to_owned()))
            } else if no_progress_turns >= request.settings.no_progress_turns {
                (GoalStatus::Paused, Some(REASON_NO_PROGRESS.to_owned()))
            } else {
                (GoalStatus::Active, None)
            }
        }
    };
    SessionGoal {
        status,
        turn_count,
        tokens_used,
        requests_used,
        active_time_ms,
        no_progress_turns,
        revision: goal.revision.saturating_add(1),
        last_reason: reason,
        updated_at_ms: now_ms,
        ..goal.clone()
    }
}
