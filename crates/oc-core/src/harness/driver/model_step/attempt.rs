//! 单次模型请求尝试：流式消费、成本记账、预算校验与流式工具执行器驱动。

use std::time::Instant;

use tokio::sync::watch;

use crate::domain::models::ModelCallKind;
use crate::harness::budget::{BudgetExceeded, BudgetKind};
use crate::harness::error::HarnessError;
use crate::harness::provider::{ChatRequest, ChatResponse, ProviderError};
use crate::harness::telemetry::ATTR_MODEL;
use crate::harness::telemetry::{SpanSpec, SpanStatus};

use super::super::loop_runner::LoopState;
use super::super::state_machine::StateMachineAgentLoop;
use super::super::support::{elapsed_ms, usage_update};
use super::stream_tools::StreamingToolRunner;

const MODEL_CALL_SPAN: &str = "model.call";
const MODEL_LATENCY_METRIC: &str = "model.latency_ms";
const TOKENS_INPUT_METRIC: &str = "tokens.input";
const TOKENS_OUTPUT_METRIC: &str = "tokens.output";
const CANCELLED_REASON: &str = "cancelled";

impl StateMachineAgentLoop {
    pub(super) async fn complete_model(
        &self,
        state: &mut LoopState<'_>,
        request: ChatRequest,
        cancel: watch::Receiver<bool>,
        streaming: &mut StreamingToolRunner,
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
        let attempt = ModelAttempt {
            request,
            cancel,
            model,
            started,
            streaming,
        };
        match self.invoke_model(state, attempt).await {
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
        attempt: ModelAttempt<'_>,
    ) -> Result<ChatResponse, HarnessError> {
        let ModelAttempt {
            request,
            cancel,
            model,
            started,
            streaming,
        } = attempt;
        self.budget
            .check_wall_time(state.meta.run_id, self.clock.now_ms())?;
        self.check_model_usage_budgets(state.meta.run_id)?;
        let remaining = self.remaining_wall_time(state.meta.run_id)?;
        let provider_result = tokio::time::timeout(remaining, async {
            let stream = self.provider.stream(request, cancel).await?;
            super::super::model_stream::collect_stream_with_events(
                stream,
                state,
                self.transient_events.as_ref(),
                |index, call| streaming.on_tool_call(index, call),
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
        let attrs = [(ATTR_MODEL, model.as_str())];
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
                &model,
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

/// 单次模型尝试的请求参数与流式工具执行器。
struct ModelAttempt<'a> {
    request: ChatRequest,
    cancel: watch::Receiver<bool>,
    model: String,
    started: Instant,
    streaming: &'a mut StreamingToolRunner,
}
