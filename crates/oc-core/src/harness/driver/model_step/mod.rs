//! 模型步：上下文准备、自动压缩、Provider 调用、恢复决策与响应落库编排。

mod attempt;
mod finish;
mod hooks;
mod stream_tools;

pub(in crate::harness::driver) use finish::to_message_reasoning;
pub(super) use hooks::ResolvedModel;

use std::time::Instant;

use oc_agent::AgentRun;
use tokio::sync::watch;

use crate::harness::context::{ContextProjection, PromptCacheRequest};
use crate::harness::error::HarnessError;
use crate::harness::hooks::HookEvent;
use crate::harness::provider::{ChatRequest, ChatResponse, ToolDefinition};

use super::loop_runner::LoopState;
use super::pipeline::stage::{StageTimer, TurnStage};
use super::recovery_step::{RecoveryOutcome, provider_attempts};
use super::state_machine::StateMachineAgentLoop;
use super::step::ModelStepSummary;
use super::support::elapsed_ms;
use stream_tools::StreamingToolRunner;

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
            state.prefetched_tickets.clear();
            state.prefetched_tool_results.clear();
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
            let mut streaming = StreamingToolRunner::start(self, state, cancel.clone());
            let result = self
                .complete_model(state, request, cancel.clone(), &mut streaming)
                .await;
            match &result {
                Ok(_) => model_timer.finish_ok(),
                Err(error) => model_timer.finish_error(error.failure_code()),
            }
            let latency_ms = elapsed_ms(started);
            let flow = match result {
                Ok(mut response) => {
                    self.emit_post_model_request(state, &resolved, &response, latency_ms)
                        .await;
                    let finish = match self
                        .evaluate_request_finish(state, &resolved, &response, latency_ms)
                        .await
                    {
                        Ok(finish) => finish,
                        Err(error) => {
                            streaming.discard();
                            self.emit_stream_reset(state, "request_finish_error");
                            return Err(error);
                        }
                    };
                    if let Some(reason) = finish.retry_reason {
                        streaming.discard();
                        self.emit_stream_reset(state, "request_finish_retry");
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
                        streaming.mark_started(state, &response.tool_calls);
                        let (tickets, records) = streaming.finish().await;
                        state.prefetched_tickets = tickets;
                        state.prefetched_tool_results = records;
                        self.on_model_response(state, run, response, &cancel)
                            .await?
                    }
                }
                Err(error) => {
                    streaming.discard();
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
            cache_read_tokens: response.usage.cache_read_tokens,
            cache_write_tokens: response.usage.cache_write_tokens,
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
                    self.emit_stream_reset(state, "response_recovery_retry");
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
                    self.emit_stream_reset(state, "response_recovery_retry");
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
                self.emit_stream_reset(state, "model_error_retry");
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
            reasoning_effort: settings.reasoning_effort.clone(),
        }
    }

    fn emit_stream_reset(&self, state: &mut LoopState<'_>, reason: &str) {
        super::model_stream::publish_stream_reset(state, self.transient_events.as_ref(), reason);
    }
}

enum ModelStepOutcome {
    Retry { rebuild_context: bool },
    Done(ModelStepSummary),
}
