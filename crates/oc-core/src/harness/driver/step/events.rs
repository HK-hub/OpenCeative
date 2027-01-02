//! Step 生命周期持久事件：`StepStarted` 上下文指纹与 `StepEnded` 结果摘要。

use std::fmt::Write as _;
use std::time::Instant;

use oc_protocol::EventKind;
use ring::digest::{SHA256, digest};
use serde_json::json;

use crate::constants::event_payload;
use crate::harness::error::HarnessError;
use crate::harness::hooks::{HookEvent, HookPayload, StepPayload};

use super::super::context_step::ModelTurnPacket;
use super::super::loop_runner::LoopState;
use super::super::model_step::ResolvedModel;
use super::super::state_machine::StateMachineAgentLoop;
use super::StepRuntime;

/// Step 开始观察 Hook 的状态名。
const STEP_STATUS_STARTED: &str = "started";

/// 单次模型尝试成功后的摘要，供 StepEnded 与上游观测使用。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::harness::driver) struct ModelStepSummary {
    pub(in crate::harness::driver) finish_reason: Option<String>,
    pub(in crate::harness::driver) input_tokens: u64,
    pub(in crate::harness::driver) output_tokens: u64,
    pub(in crate::harness::driver) cache_read_tokens: u64,
    pub(in crate::harness::driver) cache_write_tokens: u64,
    pub(in crate::harness::driver) tool_call_count: usize,
}

/// 逻辑 Step 的产出类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::harness::driver) enum StepOutcome {
    /// 模型返回最终文本。
    Text,
    /// 模型返回工具调用并已完成工具批次。
    Tools,
}

impl StepOutcome {
    pub(in crate::harness::driver) const fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Tools => "tools",
        }
    }
}

/// Step 完成摘要。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::harness::driver) struct StepEndSummary {
    pub(in crate::harness::driver) outcome: StepOutcome,
    pub(in crate::harness::driver) finish_reason: Option<String>,
    pub(in crate::harness::driver) input_tokens: u64,
    pub(in crate::harness::driver) output_tokens: u64,
    pub(in crate::harness::driver) cache_read_tokens: u64,
    pub(in crate::harness::driver) cache_write_tokens: u64,
    pub(in crate::harness::driver) tool_call_count: usize,
}

impl StepEndSummary {
    pub(in crate::harness::driver) fn text(model: ModelStepSummary) -> Self {
        Self::from_model(model, StepOutcome::Text)
    }

    pub(in crate::harness::driver) fn tools(model: ModelStepSummary, tool_count: usize) -> Self {
        Self {
            tool_call_count: tool_count,
            ..Self::from_model(model, StepOutcome::Tools)
        }
    }

    fn from_model(model: ModelStepSummary, outcome: StepOutcome) -> Self {
        Self {
            outcome,
            finish_reason: model.finish_reason,
            input_tokens: model.input_tokens,
            output_tokens: model.output_tokens,
            cache_read_tokens: model.cache_read_tokens,
            cache_write_tokens: model.cache_write_tokens,
            tool_call_count: model.tool_call_count,
        }
    }
}

impl StateMachineAgentLoop {
    pub(in crate::harness::driver) async fn emit_step_started(
        &self,
        state: &mut LoopState<'_>,
        step: u32,
        resolved: &ResolvedModel,
        packet: &ModelTurnPacket,
    ) -> Result<(), HarnessError> {
        let started_at = Instant::now();
        let payload = json!({
            event_payload::RUN_ID: state.meta.run_id,
            event_payload::TURN_ID: state.meta.turn_id,
            event_payload::STEP: step,
            event_payload::MODEL: resolved.model,
            event_payload::PROMPT_SHA256: prompt_sha256(&packet.system_prompt),
            event_payload::SYSTEM_PROMPT_CHARS: packet.system_prompt.chars().count(),
            event_payload::MESSAGE_COUNT: packet.stats.message_count,
            event_payload::TOOL_COUNT: packet.stats.tool_count,
            event_payload::DEFERRED_TOOL_COUNT: packet.stats.deferred_tool_count,
            event_payload::ESTIMATED_TOKENS: packet.stats.estimated_tokens,
            event_payload::COMPACTION_APPLIED: packet.stats.compaction_applied,
            event_payload::MEMORY_COUNT: packet.stats.memory_count,
            event_payload::SKILL_COUNT: packet.stats.skill_count,
        });
        self.append_event(&state.session.id, EventKind::StepStarted, payload)
            .await?;
        state.step_runtime = Some(StepRuntime { step, started_at });
        let hook_payload = StepPayload {
            step,
            model: state.effective_model().to_owned(),
            status: Some(STEP_STATUS_STARTED.to_owned()),
            outcome: None,
        };
        self.observe_step_hook(state, HookEvent::StepStarted, hook_payload)
            .await;
        Ok(())
    }

    pub(in crate::harness::driver) async fn emit_step_ended(
        &self,
        state: &LoopState<'_>,
        step: u32,
        summary: Option<&StepEndSummary>,
        error: Option<&HarnessError>,
    ) -> Result<(), HarnessError> {
        let duration_ms = state
            .step_runtime
            .filter(|runtime| runtime.step == step)
            .map_or(0, |runtime| {
                u64::try_from(runtime.started_at.elapsed().as_millis()).unwrap_or(u64::MAX)
            });
        let (status, outcome, error_code) = match error {
            Some(HarnessError::Cancelled) => ("cancelled", "cancelled", Some("cancelled")),
            Some(error) => ("failed", "failed", Some(error.failure_code())),
            None => (
                "completed",
                summary.map_or("unknown", |summary| summary.outcome.as_str()),
                None,
            ),
        };
        let mut payload = json!({
            event_payload::RUN_ID: state.meta.run_id,
            event_payload::TURN_ID: state.meta.turn_id,
            event_payload::STEP: step,
            event_payload::STATUS: status,
            event_payload::OUTCOME: outcome,
            event_payload::DURATION_MS: duration_ms,
        });
        if let Some(summary) = summary {
            payload[event_payload::TOOL_CALL_COUNT] = json!(summary.tool_call_count);
            payload[event_payload::INPUT_TOKENS] = json!(summary.input_tokens);
            payload[event_payload::OUTPUT_TOKENS] = json!(summary.output_tokens);
            payload[event_payload::CACHE_READ_TOKENS] = json!(summary.cache_read_tokens);
            payload[event_payload::CACHE_WRITE_TOKENS] = json!(summary.cache_write_tokens);
            if let Some(reason) = &summary.finish_reason {
                payload[event_payload::FINISH_REASON] = json!(reason);
            }
        }
        if let Some(code) = error_code {
            payload[event_payload::ERROR_CODE] = json!(code);
        }
        self.append_event(&state.session.id, EventKind::StepEnded, payload)
            .await?;
        let hook_payload = StepPayload {
            step,
            model: state.effective_model().to_owned(),
            status: Some(status.to_owned()),
            outcome: Some(outcome.to_owned()),
        };
        self.observe_step_hook(state, HookEvent::StepEnded, hook_payload)
            .await;
        Ok(())
    }

    /// 触发 Step 生命周期观察 Hook；阻断结果仅记录日志，不影响核心流程。
    async fn observe_step_hook(
        &self,
        state: &LoopState<'_>,
        event: HookEvent,
        payload: StepPayload,
    ) {
        let outcome = self
            .observe_hook(self.hook_scope(state), event, HookPayload::Step(payload))
            .await;
        if let Some(reason) = outcome.block_reason() {
            tracing::warn!(
                reason = %reason,
                event = event.as_str(),
                "Step 观察 Hook 返回阻断，已忽略"
            );
        }
    }
}

fn prompt_sha256(prompt: &str) -> String {
    let digest = digest(&SHA256, prompt.as_bytes());
    let mut rendered = String::with_capacity(digest.as_ref().len() * 2);
    for byte in digest.as_ref() {
        let _ = write!(&mut rendered, "{byte:02x}");
    }
    rendered
}
