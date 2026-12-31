//! 模型步：上下文准备、自动压缩、Provider 调用、恢复决策与响应落库编排。

mod finish;
mod hooks;

pub(in crate::harness::driver) use finish::to_message_reasoning;
pub(super) use hooks::ResolvedModel;

use std::time::Instant;

use oc_agent::AgentRun;
use tokio::sync::watch;

use crate::domain::models::ModelCallKind;
use crate::harness::budget::{BudgetExceeded, BudgetKind};
use crate::harness::context::{ContextProjection, PromptCacheRequest};
use crate::harness::error::HarnessError;
use crate::harness::hooks::HookEvent;
use crate::harness::provider::{ChatRequest, ChatResponse, ProviderError, ToolDefinition};
use crate::harness::telemetry::ATTR_MODEL;
use crate::harness::telemetry::{SpanSpec, SpanStatus};

use super::loop_runner::LoopState;
use super::pipeline::stage::{StageTimer, TurnStage};
use super::recovery_step::{RecoveryOutcome, provider_attempts};
use super::state_machine::StateMachineAgentLoop;
use super::step::ModelStepSummary;
use super::support::{elapsed_ms, usage_update};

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
        step: u32,
        cancel: watch::Receiver<bool>,
    ) -> Result<ModelStepSummary, HarnessError> {
        self.emit_pre_step(state, step).await?;
        let context_timer = StageTimer::start(self, TurnStage::Context);
        let mut resolved = self.emit_model_resolved(state).await?;
        let mut packet = match self.prepare_model_context(state, cancel.clone()).await {
            Ok(packet) => {
                context_timer.finish_ok();
                packet
            }
            Err(error) => {
                context_timer.finish_error(error.failure_code());
                return Err(error);
            }
        };
        self.emit_step_started(state, step, &resolved, &packet)
            .await?;
        let mut request_finish_retries = 0u32;
        loop {
            self.emit_pre_model_request(state, &packet, &resolved)
                .await?;
            let request = self.chat_request(
                state,
                packet.projection.clone(),
                packet.tools.clone(),
                &packet.system_prompt,
            );
            let started = Instant::now();
            let model_timer = StageTimer::start(self, TurnStage::Model);
            let result = self.complete_model(state, request, cancel.clone()).await;
            match &result {
                Ok(_) => model_timer.finish_ok(),
                Err(error) => model_timer.finish_error(error.failure_code()),
            }
            let latency_ms = elapsed_ms(started);
            let flow = match result {
                Ok(mut response) => {
                    self.emit_post_model_request(state, &resolved, &response, latency_ms)
                        .await;
                    let finish = self
                        .evaluate_request_finish(state, &resolved, &response, latency_ms)
                        .await?;
                    if let Some(reason) = finish.retry_reason {
                        let max_retries = state.settings.hooks.request_finish_max_retries;
                        if request_finish_retries >= max_retries {
                            return Err(HarnessError::HookRetryExhausted {
                                event: HookEvent::RequestFinish.as_str(),
                                attempts: request_finish_retries,
                                reason,
                            });
                        }
                        request_finish_retries = request_finish_retries.saturating_add(1);
                        ModelStepOutcome::Retry {
                            rebuild_context: finish.context_injected,
                        }
                    } else {
                        if let Some(output) = finish.updated_output {
                            response.content = Some(output);
                        }
                        self.on_model_response(state, run, response, &cancel)
                            .await?
                    }
                }
                Err(error) => {
                    self.emit_model_request_failed(state, &resolved, &error, latency_ms)
                        .await;
                    self.on_model_error(state, error, &cancel).await?
                }
            };
            match flow {
                ModelStepOutcome::Done(summary) => return Ok(summary),
                ModelStepOutcome::Retry { rebuild_context } => {
                    if rebuild_context {
                        resolved = self.emit_model_resolved(state).await?;
                        let timer = StageTimer::start(self, TurnStage::Context);
                        packet = match self.prepare_model_context(state, cancel.clone()).await {
                            Ok(packet) => {
                                timer.finish_ok();
                                packet
                            }
                            Err(error) => {
                                timer.finish_error(error.failure_code());
                                return Err(error);
                            }
                        };
                    }
                }
            }
        }
    }

    async fn on_model_response(
        &self,
        state: &mut LoopState<'_>,
        run: &mut AgentRun,
        response: ChatResponse,
        cancel: &watch::Receiver<bool>,
    ) -> Result<ModelStepOutcome, HarnessError> {
        let summary = ModelStepSummary {
            finish_reason: response.finish_reason.clone(),
            input_tokens: response.usage.input_tokens,
            output_tokens: response.usage.output_tokens,
            tool_call_count: response.tool_calls.len(),
        };
        if response.tool_calls.is_empty()
            && let Some(failure) = self
                .failure_classifier
                .classify_finish_reason(response.finish_reason.as_deref())
        {
            let attempted_model = state.effective_model().to_owned();
            state.recovery.record_attempted_model(&attempted_model);
            let decision =
                self.decide_recovery(state, failure, 1, response.finish_reason.as_deref());
            match self
                .apply_model_recovery(state, &decision, Some(&response), cancel)
                .await?
            {
                RecoveryOutcome::Retried { rebuild_context } => {
                    return Ok(ModelStepOutcome::Retry { rebuild_context });
                }
                RecoveryOutcome::FinishTruncated => {
                    self.record_recovery_exhausted(failure);
                    self.finish_text_response(state, run, response).await?;
                    return Ok(ModelStepOutcome::Done(summary));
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
            let decision =
                self.decide_recovery(state, failure, 1, response.finish_reason.as_deref());
            match self
                .apply_model_recovery(state, &decision, None, cancel)
                .await?
            {
                RecoveryOutcome::Retried { rebuild_context } => {
                    return Ok(ModelStepOutcome::Retry { rebuild_context });
                }
                RecoveryOutcome::FinishTruncated | RecoveryOutcome::NotRecoverable => {
                    self.record_recovery_exhausted(failure);
                    return Err(HarnessError::EmptyModelResponse);
                }
            }
        }
        if response.tool_calls.is_empty() {
            self.finish_text_response(state, run, response).await?;
        } else {
            self.finish_tool_response(state, run, response).await?;
        }
        Ok(ModelStepOutcome::Done(summary))
    }

    async fn on_model_error(
        &self,
        state: &mut LoopState<'_>,
        error: HarnessError,
        cancel: &watch::Receiver<bool>,
    ) -> Result<ModelStepOutcome, HarnessError> {
        let attempted_model = state.effective_model().to_owned();
        state.recovery.record_attempted_model(&attempted_model);
        let failure = self.failure_classifier.classify_error(&error);
        let decision = self.decide_recovery(state, failure, provider_attempts(&error), None);
        match self
            .apply_model_recovery(state, &decision, None, cancel)
            .await?
        {
            RecoveryOutcome::Retried { rebuild_context } => {
                Ok(ModelStepOutcome::Retry { rebuild_context })
            }
            RecoveryOutcome::FinishTruncated | RecoveryOutcome::NotRecoverable => {
                self.record_recovery_exhausted(failure);
                Err(error)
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
                .with_attribute(
                    crate::harness::telemetry::ATTR_SESSION_ID,
                    state.session.id.clone(),
                ),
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
}

enum ModelStepOutcome {
    Retry { rebuild_context: bool },
    Done(ModelStepSummary),
}
