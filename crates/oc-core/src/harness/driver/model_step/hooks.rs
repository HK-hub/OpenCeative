//! 模型步 Hook 事件发射：模型解析、请求前、成功/失败响应与上下文负载封装。

use crate::harness::error::HarnessError;
use crate::harness::hooks::{HookEvent, HookPayload, ModelPayload};
use crate::harness::provider::ChatResponse;

use super::super::context_step::ModelTurnPacket;
use super::super::hook_events::hook_blocked;
use super::super::loop_runner::LoopState;
use super::super::state_machine::StateMachineAgentLoop;

pub(in crate::harness::driver) struct ResolvedModel {
    pub(in crate::harness::driver) model: String,
    pub(in crate::harness::driver) requested: String,
    pub(in crate::harness::driver) source: String,
}

impl StateMachineAgentLoop {
    pub(super) async fn emit_model_resolved(
        &self,
        state: &mut LoopState<'_>,
    ) -> Result<ResolvedModel, HarnessError> {
        let policy = state.current_model_policy();
        let (provider, protocol) = self.provider_identity();
        let payload = ModelPayload {
            model: policy.model.clone(),
            provider,
            protocol,
            requested_model: Some(state.settings.default_model.clone()),
            selection_source: Some(policy.source.as_str().to_owned()),
            ..ModelPayload::default()
        };
        let outcome = self
            .inject_hook(state, HookEvent::ModelResolved, HookPayload::Model(payload))
            .await;
        if let Some(error) = hook_blocked(HookEvent::ModelResolved, &outcome) {
            return Err(error);
        }
        Ok(ResolvedModel {
            model: policy.model,
            requested: state.settings.default_model.clone(),
            source: policy.source.as_str().to_owned(),
        })
    }

    pub(super) async fn emit_pre_model_request(
        &self,
        state: &mut LoopState<'_>,
        packet: &ModelTurnPacket,
        resolved: &ResolvedModel,
    ) -> Result<(), HarnessError> {
        let (provider, protocol) = self.provider_identity();
        let payload = ModelPayload {
            model: resolved.model.clone(),
            provider,
            protocol,
            requested_model: Some(resolved.requested.clone()),
            selection_source: Some(resolved.source.clone()),
            message_count: Some(packet.projection.messages.len()),
            tool_count: Some(packet.tools.len()),
            estimated_tokens: Some(packet.projection.estimated_tokens),
            ..ModelPayload::default()
        };
        let outcome = self
            .inject_hook(
                state,
                HookEvent::PreModelRequest,
                HookPayload::Model(payload),
            )
            .await;
        if let Some(error) = hook_blocked(HookEvent::PreModelRequest, &outcome) {
            return Err(error);
        }
        Ok(())
    }

    pub(super) async fn emit_post_model_request(
        &self,
        state: &mut LoopState<'_>,
        resolved: &ResolvedModel,
        response: &ChatResponse,
        latency_ms: u64,
    ) {
        let (provider, protocol) = self.provider_identity();
        let payload = ModelPayload {
            model: resolved.model.clone(),
            provider,
            protocol,
            requested_model: Some(resolved.requested.clone()),
            selection_source: Some(resolved.source.clone()),
            finish_reason: response.finish_reason.clone(),
            input_tokens: Some(response.usage.input_tokens),
            output_tokens: Some(response.usage.output_tokens),
            tool_call_count: Some(response.tool_calls.len()),
            latency_ms: Some(latency_ms),
            ..ModelPayload::default()
        };
        let _ = self
            .inject_hook(
                state,
                HookEvent::PostModelRequest,
                HookPayload::Model(payload),
            )
            .await;
    }

    pub(super) async fn emit_model_request_failed(
        &self,
        state: &mut LoopState<'_>,
        resolved: &ResolvedModel,
        error: &HarnessError,
        latency_ms: u64,
    ) {
        let (provider, protocol) = self.provider_identity();
        let payload = ModelPayload {
            model: resolved.model.clone(),
            provider,
            protocol,
            requested_model: Some(resolved.requested.clone()),
            selection_source: Some(resolved.source.clone()),
            latency_ms: Some(latency_ms),
            error_code: Some(error.failure_code().to_owned()),
            ..ModelPayload::default()
        };
        let _ = self
            .inject_hook(
                state,
                HookEvent::ModelRequestFailed,
                HookPayload::Model(payload),
            )
            .await;
    }
}
