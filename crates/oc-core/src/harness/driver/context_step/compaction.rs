//! 模型步上下文压缩：阈值/溢出压缩、Hook、成本记账与压缩后重载。

use std::sync::Arc;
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
use super::background::BackgroundCompaction;

const AUTO_COMPACTION_METRIC: &str = "compaction.auto";
const OVERFLOW_COMPACTION_METRIC: &str = "compaction.overflow";
const COMPACTION_TRIGGER_ATTR: &str = "trigger";

impl StateMachineAgentLoop {
    /// 启动后台异步压缩：完成预检与 PreCompact Hook 后并发执行摘要任务。
    ///
    /// 不阻塞当前模型请求；结果在下一步准备、溢出恢复或回合结束时由
    /// [`Self::absorb_background_compaction`] 汇合并记账/发事件。
    pub(in crate::harness::driver) async fn start_background_compaction(
        &self,
        state: &mut LoopState<'_>,
        reason: CompactionReason,
        system_prompt: &str,
        tools: Vec<crate::harness::provider::ToolDefinition>,
        cancel: watch::Receiver<bool>,
    ) -> Result<bool, HarnessError> {
        if state.background_compaction.is_some() {
            return Ok(false);
        }
        let _ = self.remaining_compaction_budget(state)?;
        let model = state
            .settings
            .compaction_model
            .clone()
            .unwrap_or_else(|| state.effective_model().to_owned());
        let policy = self.compaction_policy(&state.settings, &model, tools, system_prompt);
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
        let engine = Arc::clone(&self.compaction);
        let started_at = Instant::now();
        let handle = tokio::spawn(async move { engine.compact(request, cancel).await });
        tracing::debug!(session_id = %state.session.id, trigger = reason.as_str(), "已启动后台异步压缩");
        state.background_compaction = Some(BackgroundCompaction {
            reason,
            model,
            started_at,
            handle: Some(handle),
        });
        Ok(true)
    }

    /// 汇合在途后台压缩：成功则记账、发 PostCompact 并可选重载上下文；被取消返回
    /// `Cancelled`；摘要失败/任务异常按失败降级返回 `false` 交由同步路径重试。
    pub(in crate::harness::driver) async fn absorb_background_compaction(
        &self,
        state: &mut LoopState<'_>,
        context: Option<&mut ModelContext>,
    ) -> Result<bool, HarnessError> {
        let Some(mut background) = state.background_compaction.take() else {
            return Ok(false);
        };
        let Some(mut handle) = background.handle.take() else {
            return Ok(false);
        };
        let reason = background.reason;
        let model = std::mem::take(&mut background.model);
        let started_at = background.started_at;
        let remaining = self.remaining_wall_time(state.meta.run_id)?;
        let joined = match tokio::time::timeout(remaining, &mut handle).await {
            Ok(joined) => joined,
            Err(_) => {
                handle.abort();
                let budget = self.budget.snapshot(state.meta.run_id, self.clock.now_ms());
                return Err(BudgetExceeded::new(
                    BudgetKind::WallTimeMs,
                    budget.usage.elapsed_ms,
                    budget.limits.max_wall_time_ms,
                )
                .into());
            }
        };
        match joined {
            Ok(Ok(Some(outcome))) => {
                self.record_compaction_result(
                    state,
                    &model,
                    reason,
                    &outcome,
                    elapsed_ms(started_at),
                )
                .await?;
                if let Some(context) = context {
                    self.reload_compacted_context(state, context).await?;
                }
                self.emit_compact_post(state, reason, &outcome).await;
                Ok(true)
            }
            Ok(Ok(None)) => Ok(false),
            Ok(Err(CompactionError::Cancelled)) => Err(HarnessError::Cancelled),
            Ok(Err(error)) => {
                tracing::warn!(error = %error, "后台压缩失败，后续按需回退同步压缩");
                Ok(false)
            }
            Err(error) => {
                tracing::warn!(error = %error, "后台压缩任务异常结束");
                Ok(false)
            }
        }
    }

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
        self.emit_compact_post(state, reason, &outcome).await;
        Ok(true)
    }

    async fn emit_compact_post(
        &self,
        state: &LoopState<'_>,
        reason: CompactionReason,
        outcome: &CompactionOutcome,
    ) {
        let hook_scope = self.hook_scope(state);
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
