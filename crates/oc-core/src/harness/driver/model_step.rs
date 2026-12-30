//! 模型步：上下文准备、自动压缩、Provider 调用与响应落库。

use std::time::Instant;

use oc_agent::AgentRun;
use oc_protocol::{EventKind, ToolCallSpec, ToolTicket};
use serde_json::json;
use tokio::sync::watch;

use crate::constants::event_payload;
use crate::domain::models::{MessageDraft, ModelCallKind};
use crate::domain::repositories::with_unit_of_work;
use crate::harness::budget::{BudgetExceeded, BudgetKind};
use crate::harness::context::{ContextProjection, PromptCacheRequest};
use crate::harness::error::HarnessError;
use crate::harness::provider::{
    ChatRequest, ChatResponse, ProviderError, ProviderToolCall, ReasoningBlock, ReasoningKind,
    ToolDefinition,
};
use crate::harness::telemetry::{ATTR_MODEL, ATTR_SESSION_ID};
use crate::harness::telemetry::{SpanSpec, SpanStatus};
use crate::harness::tool_executor::arguments_digest;

use super::context_step::ModelTurnPacket;
use super::loop_runner::LoopState;
use super::recovery_step::{RecoveryOutcome, provider_attempts};
use super::state_machine::StateMachineAgentLoop;
use super::support::{elapsed_ms, usage_update};
use super::types::TurnMeta;

const MODEL_CALL_SPAN: &str = "model.call";
const MODEL_LATENCY_METRIC: &str = "model.latency_ms";
const TOKENS_INPUT_METRIC: &str = "tokens.input";
const TOKENS_OUTPUT_METRIC: &str = "tokens.output";
const CANCELLED_REASON: &str = "cancelled";

impl StateMachineAgentLoop {
    pub(super) async fn model_step(
        &self,
        state: &mut LoopState<'_>,
        run: &mut AgentRun,
        cancel: watch::Receiver<bool>,
    ) -> Result<(), HarnessError> {
        loop {
            let ModelTurnPacket {
                projection,
                tools,
                system_prompt,
            } = self.prepare_model_context(state, cancel.clone()).await?;
            let request = self.chat_request(state, projection, tools, &system_prompt);
            match self.complete_model(state, request, cancel.clone()).await {
                Ok(response) => {
                    if response.tool_calls.is_empty()
                        && let Some(failure) = self
                            .failure_classifier
                            .classify_finish_reason(response.finish_reason.as_deref())
                    {
                        let attempted_model = state.effective_model().to_owned();
                        state.recovery.record_attempted_model(&attempted_model);
                        let decision = self.decide_recovery(
                            state,
                            failure,
                            1,
                            response.finish_reason.as_deref(),
                        );
                        match self
                            .apply_model_recovery(state, &decision, Some(&response), &cancel)
                            .await?
                        {
                            RecoveryOutcome::Retried => continue,
                            RecoveryOutcome::FinishTruncated => {
                                self.record_recovery_exhausted(failure);
                                return self.finish_text_response(state, run, response).await;
                            }
                            RecoveryOutcome::NotRecoverable => {
                                self.record_recovery_exhausted(failure);
                                return Err(HarnessError::RecoveryExhausted {
                                    reason: failure.as_str(),
                                });
                            }
                        }
                    }
                    if response.tool_calls.is_empty()
                        && response
                            .content
                            .as_deref()
                            .is_none_or(|content| content.trim().is_empty())
                    {
                        let failure = self
                            .failure_classifier
                            .classify_error(&HarnessError::EmptyModelResponse);
                        let decision = self.decide_recovery(
                            state,
                            failure,
                            1,
                            response.finish_reason.as_deref(),
                        );
                        match self
                            .apply_model_recovery(state, &decision, None, &cancel)
                            .await?
                        {
                            RecoveryOutcome::Retried => continue,
                            RecoveryOutcome::FinishTruncated | RecoveryOutcome::NotRecoverable => {
                                self.record_recovery_exhausted(failure);
                                return Err(HarnessError::EmptyModelResponse);
                            }
                        }
                    }
                    return if response.tool_calls.is_empty() {
                        self.finish_text_response(state, run, response).await
                    } else {
                        self.finish_tool_response(state, run, response).await
                    };
                }
                Err(error) => {
                    let attempted_model = state.effective_model().to_owned();
                    state.recovery.record_attempted_model(&attempted_model);
                    let failure = self.failure_classifier.classify_error(&error);
                    let decision =
                        self.decide_recovery(state, failure, provider_attempts(&error), None);
                    match self
                        .apply_model_recovery(state, &decision, None, &cancel)
                        .await?
                    {
                        RecoveryOutcome::Retried => continue,
                        RecoveryOutcome::FinishTruncated | RecoveryOutcome::NotRecoverable => {
                            self.record_recovery_exhausted(failure);
                            return Err(error);
                        }
                    }
                }
            }
        }
    }

    pub(super) fn chat_request(
        &self,
        state: &LoopState<'_>,
        projection: ContextProjection,
        tools: Vec<ToolDefinition>,
        system_prompt: &str,
    ) -> ChatRequest {
        let settings = &state.settings;
        let model = state.effective_model().to_owned();
        let prompt_cache = settings.prompt_cache_enabled.then(|| {
            self.prompt_cache.plan(&PromptCacheRequest {
                model: &model,
                system_prompt,
                tools: &tools,
                supports_prompt_cache: self.provider.capabilities(&model).supports_prompt_cache,
            })
        });
        ChatRequest {
            model,
            messages: projection.messages,
            tools,
            structured_output: None,
            prompt_cache: prompt_cache.flatten(),
            max_output_tokens: state.recovery.max_output_tokens_override(),
        }
    }

    async fn complete_model(
        &self,
        state: &mut LoopState<'_>,
        request: ChatRequest,
        cancel: watch::Receiver<bool>,
    ) -> Result<ChatResponse, HarnessError> {
        let model = request.model.clone();
        let span = self.telemetry.span(
            SpanSpec::new(MODEL_CALL_SPAN)
                .with_attribute(ATTR_MODEL, model.clone())
                .with_attribute(ATTR_SESSION_ID, state.session.id.clone()),
        );
        let started = Instant::now();
        match self
            .invoke_model(state, request, cancel, &model, started)
            .await
        {
            Ok(response) => {
                span.finish(SpanStatus::Ok);
                Ok(response)
            }
            Err(HarnessError::Cancelled) => {
                span.finish(SpanStatus::Error(CANCELLED_REASON.to_owned()));
                Err(HarnessError::Cancelled)
            }
            Err(HarnessError::Provider(error)) => {
                span.finish(SpanStatus::Error(error.failure_kind_name().to_owned()));
                Err(HarnessError::Provider(error))
            }
            Err(error) => {
                span.finish(SpanStatus::Error(error.failure_code().to_owned()));
                Err(error)
            }
        }
    }

    async fn invoke_model(
        &self,
        state: &mut LoopState<'_>,
        request: ChatRequest,
        cancel: watch::Receiver<bool>,
        model: &str,
        started: Instant,
    ) -> Result<ChatResponse, HarnessError> {
        self.budget
            .check_wall_time(state.meta.run_id, self.clock.now_ms())?;
        self.check_model_usage_budgets(state.meta.run_id)?;
        let remaining = self.remaining_wall_time(state.meta.run_id)?;
        let provider_result = tokio::time::timeout(remaining, async {
            let stream = self.provider.stream(request, cancel).await?;
            super::model_stream::collect_stream_with_events(
                stream,
                state,
                self.transient_events.as_ref(),
            )
            .await
        })
        .await;
        let response = match provider_result {
            Ok(Ok(response)) => response,
            Ok(Err(ProviderError::Cancelled)) => return Err(HarnessError::Cancelled),
            Ok(Err(error)) => return Err(HarnessError::Provider(error)),
            Err(_) => {
                let budget = self.budget.snapshot(state.meta.run_id, self.clock.now_ms());
                return Err(BudgetExceeded::new(
                    BudgetKind::WallTimeMs,
                    budget.usage.elapsed_ms,
                    budget.limits.max_wall_time_ms,
                )
                .into());
            }
        };
        let latency_ms = elapsed_ms(started);
        let attrs = [(ATTR_MODEL, model)];
        self.telemetry
            .histogram_ms(MODEL_LATENCY_METRIC, latency_ms as f64, &attrs);
        self.telemetry
            .counter(TOKENS_INPUT_METRIC, response.usage.input_tokens, &attrs);
        self.telemetry
            .counter(TOKENS_OUTPUT_METRIC, response.usage.output_tokens, &attrs);
        let estimate = self
            .record_model_cost(
                state,
                ModelCallKind::Conversation,
                model,
                response.usage,
                latency_ms,
            )
            .await?;
        self.budget.record_model_usage(
            state.meta.run_id,
            usage_update(response.usage, estimate.total_cost_micros),
        )?;
        self.budget
            .check_wall_time(state.meta.run_id, self.clock.now_ms())?;
        Ok(response)
    }

    async fn finish_text_response(
        &self,
        state: &LoopState<'_>,
        run: &mut AgentRun,
        response: ChatResponse,
    ) -> Result<(), HarnessError> {
        let reasoning = to_message_reasoning(&response.reasoning);
        let content = response.content.unwrap_or_default();
        if content.trim().is_empty() {
            return Err(HarnessError::EmptyModelResponse);
        }
        let draft = MessageDraft::assistant(
            state.session.id.clone(),
            content.clone(),
            reasoning,
            Vec::new(),
        );
        let payload = json!({
            event_payload::RUN_ID: state.meta.run_id,
            event_payload::TURN_ID: state.meta.turn_id,
            event_payload::CONTENT: content.as_str(),
        });
        run.record_model_response(Vec::new(), Some(content))?;
        let snapshot = self.build_snapshot(state.meta, run, Vec::new());
        let session_id = state.session.id.as_str();
        with_unit_of_work(
            &*self.unit_of_work,
            async |repos| -> Result<(), HarnessError> {
                repos.messages.append_message(draft).await?;
                repos
                    .events
                    .append_event(session_id, EventKind::AssistantMessage, payload)
                    .await?;
                repos.run_snapshots.save(snapshot).await?;
                Ok(())
            },
        )
        .await
    }

    async fn finish_tool_response(
        &self,
        state: &mut LoopState<'_>,
        run: &mut AgentRun,
        response: ChatResponse,
    ) -> Result<(), HarnessError> {
        let reasoning = to_message_reasoning(&response.reasoning);
        let content = response.content.unwrap_or_default();
        let tool_calls = response.tool_calls;
        let specs = tool_calls.iter().map(tool_call_spec).collect();
        self.messages
            .append_message(MessageDraft::assistant(
                state.session.id.clone(),
                content,
                reasoning,
                specs,
            ))
            .await?;
        let tickets = self.build_tickets(state.meta, &tool_calls)?;
        state.pending_tool_calls = tool_calls;
        run.record_model_response(tickets, None)?;
        let pending = state.pending_tool_calls.clone();
        let snapshot = self.build_snapshot(state.meta, run, pending);
        self.save_snapshot(snapshot).await
    }

    fn build_tickets(
        &self,
        meta: TurnMeta<'_>,
        calls: &[ProviderToolCall],
    ) -> Result<Vec<ToolTicket>, HarnessError> {
        calls
            .iter()
            .enumerate()
            .map(|(index, call)| {
                let call_index = u32::try_from(index)
                    .map_err(|_| HarnessError::Internal("工具调用数量超过 u32 上限".to_owned()))?;
                Ok(ToolTicket {
                    id: self.ids.new_id(),
                    run_id: meta.run_id.to_owned(),
                    call_index,
                    tool_name: call.name.clone(),
                    arguments_digest: arguments_digest(&call.arguments),
                    issued_at_ms: self.clock.now_ms(),
                })
            })
            .collect()
    }
}

fn tool_call_spec(call: &ProviderToolCall) -> ToolCallSpec {
    ToolCallSpec {
        id: call.id.clone(),
        name: call.name.clone(),
        arguments: call.arguments.clone(),
    }
}

pub(super) fn to_message_reasoning(
    blocks: &[ReasoningBlock],
) -> Vec<oc_protocol::MessageReasoningBlock> {
    blocks
        .iter()
        .map(|block| oc_protocol::MessageReasoningBlock {
            kind: match block.kind {
                ReasoningKind::Text => oc_protocol::MessageReasoningKind::Text,
                ReasoningKind::Redacted => oc_protocol::MessageReasoningKind::Redacted,
            },
            text: block.text.clone(),
            signature: block.signature.clone(),
            encrypted_content: block.encrypted_content.clone(),
            provider_item_id: block.provider_item_id.clone(),
        })
        .collect()
}
