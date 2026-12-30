//! 模型步上下文压缩：阈值/溢出压缩、Hook、成本记账与压缩后重载。

use std::time::{Duration, Instant};

use tokio::sync::watch;

use crate::domain::models::ModelCallKind;
use crate::harness::budget::{BudgetExceeded, BudgetKind};
use crate::harness::compaction::{
    CompactionError, CompactionOutcome, CompactionReason, CompactionRequest,
};
use crate::harness::error::HarnessError;
use crate::harness::hooks::{HookContext, HookDecision, HookScope};

use super::super::loop_runner::LoopState;
use super::super::state_machine::StateMachineAgentLoop;
use super::super::support::{elapsed_ms, usage_update};
use super::ModelContext;

const AUTO_COMPACTION_METRIC: &str = "compaction.auto";
const OVERFLOW_COMPACTION_METRIC: &str = "compaction.overflow";
const COMPACTION_TRIGGER_ATTR: &str = "trigger";

impl StateMachineAgentLoop {
    pub(super) async fn compact_context(
        &self,
        state: &LoopState<'_>,
        context: &mut ModelContext,
        reason: CompactionReason,
        cancel: watch::Receiver<bool>,
        system_prompt: &str,
    ) -> Result<bool, HarnessError> {
        self.budget
            .check_wall_time(state.meta.run_id, self.clock.now_ms())?;
        self.check_model_usage_budgets(state.meta.run_id)?;
        let remaining = self.remaining_wall_time(state.meta.run_id)?;
        let model = state
            .settings
            .compaction_model
            .clone()
            .unwrap_or_else(|| state.effective_model().to_owned());
        let policy = self.compaction_policy(
            &state.settings,
            &model,
            context.tools.clone(),
            system_prompt,
        );
        let hook_scope = HookScope::with_cwd(
            &state.session.id,
            state.meta.run_id,
            state.meta.turn_id,
            &state.cwd,
        );
        let instructions = match self
            .hooks
            .evaluate_async(&HookContext::compact_pre(
                hook_scope.clone(),
                reason.as_str(),
            ))
            .await
        {
            HookDecision::Block { reason } => {
                tracing::warn!(reason = %reason, "PreCompact Hook 阻断压缩");
                return Ok(false);
            }
            HookDecision::Inject { context } => Some(context),
            HookDecision::Continue => None,
        };
        let request = CompactionRequest {
            session_id: state.session.id.clone(),
            reason,
            instructions,
            policy,
        };
        let started = Instant::now();
        let Some(outcome) = self
            .run_compaction(state, request, remaining, cancel)
            .await?
        else {
            return Ok(false);
        };
        let estimate = self
            .record_model_cost(
                state,
                ModelCallKind::Compaction,
                &model,
                outcome.summary_usage,
                elapsed_ms(started),
            )
            .await?;
        self.budget.record_model_usage(
            state.meta.run_id,
            usage_update(outcome.summary_usage, estimate.total_cost_micros),
        )?;
        context.compaction = self
            .compactions
            .latest_compaction(&state.session.id)
            .await?;
        context.messages = self.load_model_messages(state).await?;
        self.telemetry.counter(
            compaction_metric(reason),
            1,
            &[(COMPACTION_TRIGGER_ATTR, reason.as_str())],
        );
        let _ = self
            .hooks
            .evaluate_async(&HookContext::compact_post(
                hook_scope,
                reason.as_str(),
                outcome.compaction.summary.clone(),
            ))
            .await;
        Ok(true)
    }

    async fn run_compaction(
        &self,
        state: &LoopState<'_>,
        request: CompactionRequest,
        remaining: Duration,
        cancel: watch::Receiver<bool>,
    ) -> Result<Option<CompactionOutcome>, HarnessError> {
        match tokio::time::timeout(remaining, self.compaction.compact(request, cancel)).await {
            Ok(Ok(outcome)) => Ok(outcome),
            Ok(Err(CompactionError::Cancelled)) => Err(HarnessError::Cancelled),
            Ok(Err(error)) => Err(HarnessError::Compaction(error)),
            Err(_) => {
                let budget = self.budget.snapshot(state.meta.run_id, self.clock.now_ms());
                Err(BudgetExceeded::new(
                    BudgetKind::WallTimeMs,
                    budget.usage.elapsed_ms,
                    budget.limits.max_wall_time_ms,
                )
                .into())
            }
        }
    }
}

fn compaction_metric(reason: CompactionReason) -> &'static str {
    match reason {
        CompactionReason::OverflowRecovery => OVERFLOW_COMPACTION_METRIC,
        CompactionReason::AutoThreshold | CompactionReason::Manual => AUTO_COMPACTION_METRIC,
    }
}
