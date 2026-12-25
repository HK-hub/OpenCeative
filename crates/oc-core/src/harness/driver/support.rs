//! Driver 快照、事件、阶段名与压缩策略辅助。

use oc_agent::{AgentRun, RunPhase};
use oc_protocol::EventKind;
use serde_json::Value;

use crate::domain::models::RunSnapshot;
use crate::harness::compaction::CompactionPolicy;
use crate::harness::error::HarnessError;
use crate::harness::provider::{ProviderToolCall, ToolDefinition};

use super::state_machine::StateMachineAgentLoop;
use super::types::TurnMeta;

impl StateMachineAgentLoop {
    pub(super) fn compaction_policy(&self, tools: Vec<ToolDefinition>) -> CompactionPolicy {
        CompactionPolicy {
            system_prompt: self.settings.system_prompt.clone(),
            model: self.settings.default_model.clone(),
            keep_recent_tokens: self.settings.keep_recent_tokens,
            max_input_chars: self.settings.max_compaction_input_chars,
            tools,
        }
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
