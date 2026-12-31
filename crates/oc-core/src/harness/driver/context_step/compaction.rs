//! 模型步上下文压缩：阈值/溢出压缩、Hook、成本记账与压缩后重载。

use std::time::{Duration, Instant};

use tokio::sync::watch;

use crate::domain::models::ModelCallKind;
use crate::harness::budget::{BudgetExceeded, BudgetKind};
use crate::harness::compaction::{
    CompactionError, CompactionOutcome, CompactionReason, CompactionRequest,
};
use crate::harness::error::HarnessError;
use crate::harness::hooks::{CompactPayload, HookContext};

use super::super::loop_runner::LoopState;
use super::super::pipeline::stage::{StageTimer, TurnStage};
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
        let timer = StageTimer::start(self, TurnStage::Compaction);
        let result = self
            .compact_context_inner(state, context, reason, cancel, system_prompt)
            .await;
        match &result {
            Ok(_) => timer.finish_ok(),
            Err(error) => timer.finish_error(error.failure_code()),
        }
        result
    }

    async fn compact_context_inner(
        &self,
        state: &LoopState<'_>,
        context: &mut ModelContext,
        reason: CompactionReason,
        cancel: watch::Receiver<bool>,
        system_prompt: &str,
    ) -> Result<bool, HarnessError> {
        let remaining = self.remaining_compaction_budget(state)?;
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
        let hook_scope = self.hook_scope(state);
        let PreCompactGate::Allow(instructions) = self.pre_compact_gate(&hook_scope, reason).await
        else {
            return Ok(false);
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
        self.record_compaction_result(state, &model, reason, &outcome, elapsed_ms(started))
            .await?;
        self.reload_compacted_context(state, context).await?;
        let post_payload = CompactPayload {
            trigger: reason.as_str().to_owned(),
            tokens_before: Some(outcome.tokens_before),
            summary: Some(outcome.compaction.summary.clone()),
            input_tokens: Some(outcome.summary_usage.input_tokens),
            output_tokens: Some(outcome.summary_usage.output_tokens),
        };
        let _ = self
            .hooks
            .evaluate_async(&HookContext::compact_post(hook_scope, post_payload))
            .await;
        Ok(true)
    }

    fn remaining_compaction_budget(&self, state: &LoopState<'_>) -> Result<Duration, HarnessError> {
        self.budget
            .check_wall_time(state.meta.run_id, self.clock.now_ms())?;
        self.check_model_usage_budgets(state.meta.run_id)?;
        Ok(self.remaining_wall_time(state.meta.run_id)?)
    }

    async fn pre_compact_gate(
        &self,
        scope: &crate::harness::hooks::HookScope,
        reason: CompactionReason,
    ) -> PreCompactGate {
        let outcome = self
            .hooks
            .evaluate_async(&HookContext::compact_pre(scope.clone(), reason.as_str()))
            .await;
        if let Some(reason) = outcome.block_reason() {
            tracing::warn!(reason = %reason, "PreCompact Hook 阻断压缩");
            PreCompactGate::Block
        } else {
            PreCompactGate::Allow(outcome.context_text())
        }
    }

    async fn record_compaction_result(
        &self,
        state: &LoopState<'_>,
        model: &str,
        reason: CompactionReason,
        outcome: &CompactionOutcome,
        elapsed_ms: u64,
    ) -> Result<(), HarnessError> {
        let estimate = self
            .record_model_cost(
                state,
                ModelCallKind::Compaction,
                model,
                outcome.summary_usage,
                elapsed_ms,
            )
            .await?;
        self.budget.record_model_usage(
            state.meta.run_id,
            usage_update(outcome.summary_usage, estimate.total_cost_micros),
        )?;
        self.telemetry.counter(
            compaction_metric(reason),
            1,
            &[(COMPACTION_TRIGGER_ATTR, reason.as_str())],
        );
        Ok(())
    }

    async fn reload_compacted_context(
        &self,
        state: &LoopState<'_>,
        context: &mut ModelContext,
    ) -> Result<(), HarnessError> {
        context.messages = self.load_model_messages(state).await?;
        let active_head = context.messages.last().map(|message| message.id.clone());
        context.compaction = match active_head.as_deref() {
            Some(head) => {
                self.compactions
                    .latest_for_head(&state.session.id, Some(head))
                    .await?
            }
            None => None,
        };
        Ok(())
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

enum PreCompactGate {
    Block,
    Allow(Option<String>),
}

fn compaction_metric(reason: CompactionReason) -> &'static str {
    match reason {
        CompactionReason::OverflowRecovery => OVERFLOW_COMPACTION_METRIC,
        CompactionReason::AutoThreshold | CompactionReason::Manual => AUTO_COMPACTION_METRIC,
    }
}
