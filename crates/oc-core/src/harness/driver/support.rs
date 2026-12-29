//! Driver 快照、事件、阶段名与压缩策略辅助。

use std::time::{Duration, Instant};

use oc_agent::{AgentRun, RunPhase};
use oc_protocol::EventKind;
use serde_json::Value;

use crate::domain::models::{ModelCallKind, RunSnapshot};
use crate::harness::budget::{BudgetExceeded, BudgetKind, BudgetUsageUpdate};
use crate::harness::compaction::CompactionPolicy;
use crate::harness::error::HarnessError;
use crate::harness::provider::{
    CostEstimate, CostRecordRequest, ProviderToolCall, TokenUsage, ToolDefinition,
};
use crate::harness::settings::HarnessSettings;

use super::loop_runner::LoopState;
use super::state_machine::StateMachineAgentLoop;
use super::types::TurnMeta;

const TOKENS_CACHE_READ_METRIC: &str = "tokens.cache_read";
const TOKENS_CACHE_WRITE_METRIC: &str = "tokens.cache_write";
const CACHE_MODEL_ATTR: &str = "model";

impl StateMachineAgentLoop {
    pub(super) fn compaction_policy(
        &self,
        settings: &HarnessSettings,
        model: &str,
        tools: Vec<ToolDefinition>,
        system_prompt: &str,
    ) -> CompactionPolicy {
        CompactionPolicy {
            system_prompt: system_prompt.to_owned(),
            model: model.to_owned(),
            keep_recent_tokens: settings.keep_recent_tokens,
            max_input_chars: settings.max_compaction_input_chars,
            tools,
        }
    }

    pub(super) fn check_model_usage_budgets(&self, run_id: &str) -> Result<(), BudgetExceeded> {
        for kind in [
            BudgetKind::TotalTokens,
            BudgetKind::OutputTokens,
            BudgetKind::CostMicros,
        ] {
            self.budget.check_limit(run_id, kind)?;
        }
        Ok(())
    }

    pub(super) fn remaining_wall_time(&self, run_id: &str) -> Result<Duration, BudgetExceeded> {
        let now = self.clock.now_ms();
        self.budget.check_wall_time(run_id, now)?;
        let budget = self.budget.snapshot(run_id, now);
        let remaining = budget
            .limits
            .max_wall_time_ms
            .saturating_sub(budget.usage.elapsed_ms);
        if remaining == 0 {
            return Err(BudgetExceeded::new(
                BudgetKind::WallTimeMs,
                budget.usage.elapsed_ms,
                budget.limits.max_wall_time_ms,
            ));
        }
        Ok(Duration::from_millis(remaining))
    }

    pub(super) async fn record_model_cost(
        &self,
        state: &LoopState<'_>,
        kind: ModelCallKind,
        model: &str,
        usage: TokenUsage,
        latency_ms: u64,
    ) -> Result<CostEstimate, HarnessError> {
        let attrs = [(CACHE_MODEL_ATTR, model)];
        self.telemetry
            .counter(TOKENS_CACHE_READ_METRIC, usage.cache_read_tokens, &attrs);
        self.telemetry
            .counter(TOKENS_CACHE_WRITE_METRIC, usage.cache_write_tokens, &attrs);
        let estimate = self
            .cost_recorder
            .record(CostRecordRequest {
                id: self.ids.new_id(),
                project_id: state.session.project_id.clone(),
                session_id: state.session.id.clone(),
                run_id: Some(state.meta.run_id.to_owned()),
                turn_id: Some(state.meta.turn_id.to_owned()),
                kind,
                model: model.to_owned(),
                usage,
                latency_ms,
                created_at_ms: self.clock.now_ms(),
            })
            .await?;
        Ok(estimate)
    }

    pub(super) fn build_snapshot(
        &self,
        meta: TurnMeta<'_>,
        run: &AgentRun,
        pending_tool_calls: Vec<ProviderToolCall>,
    ) -> RunSnapshot {
        let now = self.clock.now_ms();
        let budget = self.budget.snapshot(meta.run_id, now);
        RunSnapshot::new(
            meta.run_id,
            meta.session_id,
            meta.turn_id,
            phase_name(run.phase()),
            now,
        )
        .with_model_calls(run.model_calls(), pending_tool_calls)
        .with_budget_usage(
            budget.usage.tool_calls,
            budget.usage.total_tokens,
            budget.usage.output_tokens,
            budget.usage.cost_micros,
        )
    }

    pub(super) async fn save_snapshot(&self, snapshot: RunSnapshot) -> Result<(), HarnessError> {
        self.run_snapshots.save(snapshot).await?;
        Ok(())
    }

    pub(super) async fn append_event(
        &self,
        session_id: &str,
        kind: EventKind,
        payload: Value,
    ) -> Result<(), HarnessError> {
        self.events.append_event(session_id, kind, payload).await?;
        Ok(())
    }
}

pub(super) fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

pub(super) fn usage_update(usage: TokenUsage, cost_micros: u64) -> BudgetUsageUpdate {
    BudgetUsageUpdate {
        total_tokens: usage.input_tokens.saturating_add(usage.output_tokens),
        output_tokens: usage.output_tokens,
        cost_micros,
    }
}

pub(super) fn phase_name(phase: &RunPhase) -> &'static str {
    match phase {
        RunPhase::Ready => "ready",
        RunPhase::AwaitingModel { .. } => "awaiting_model",
        RunPhase::ToolsReady { .. } => "tools_ready",
        RunPhase::AwaitingToolResults { .. } => "awaiting_tool_results",
        RunPhase::Completed => "completed",
        RunPhase::Cancelled => "cancelled",
        RunPhase::Failed { .. } => "failed",
    }
}
