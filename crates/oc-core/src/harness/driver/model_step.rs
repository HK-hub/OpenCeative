//! 模型步：上下文准备、自动压缩、Provider 调用与响应落库。

use std::time::{Duration, Instant};

use oc_agent::AgentRun;
use oc_protocol::{EventKind, ToolCallSpec, ToolTicket};
use serde_json::json;
use tokio::sync::watch;

use crate::constants::event_payload;
use crate::domain::models::{MessageDraft, ModelCallKind};
use crate::harness::budget::{BudgetExceeded, BudgetKind, BudgetUsageUpdate};
use crate::harness::compaction::{CompactionError, CompactionRequest};
use crate::harness::context::{ContextProjection, ContextRequest};
use crate::harness::error::HarnessError;
use crate::harness::provider::{
    ChatRequest, ChatResponse, CostEstimate, CostRecordRequest, ProviderError, ProviderToolCall,
    ReasoningBlock, ReasoningKind, TokenUsage, ToolDefinition,
};
use crate::harness::telemetry::{SpanSpec, SpanStatus};
use crate::harness::tool_executor::arguments_digest;

use super::loop_runner::LoopState;
use super::state_machine::StateMachineAgentLoop;
use super::types::TurnMeta;

const MODEL_CALL_SPAN: &str = "model.call";
const TELEMETRY_MODEL_ATTR: &str = "model";
const MODEL_LATENCY_METRIC: &str = "model.latency_ms";
const TOKENS_INPUT_METRIC: &str = "tokens.input";
const TOKENS_OUTPUT_METRIC: &str = "tokens.output";
const AUTO_COMPACTION_METRIC: &str = "compaction.auto";
const CANCELLED_REASON: &str = "cancelled";

impl StateMachineAgentLoop {
    pub(super) async fn model_step(
        &self,
        state: &mut LoopState<'_>,
        run: &mut AgentRun,
        cancel: watch::Receiver<bool>,
    ) -> Result<(), HarnessError> {
        let (projection, tools) = self.prepare_model_context(state, cancel.clone()).await?;
        let request = ChatRequest {
            model: self.settings.default_model.clone(),
            messages: projection.messages,
            tools,
            structured_output: None,
        };
        let response = self.complete_model(state, request, cancel).await?;
        if response.tool_calls.is_empty() {
            self.finish_text_response(state, run, response).await
        } else {
            self.finish_tool_response(state, run, response).await
        }
    }

    async fn prepare_model_context(
        &self,
        state: &LoopState<'_>,
        cancel: watch::Receiver<bool>,
    ) -> Result<(ContextProjection, Vec<ToolDefinition>), HarnessError> {
        let session = state.session;
        let tools = self.tools.definitions();
        let mut messages = self.messages.list_messages(&session.id).await?;
        let mut compaction = self.compactions.latest_compaction(&session.id).await?;
        let estimated = self.context.estimate(&ContextRequest {
            system_prompt: &self.settings.system_prompt,
            messages: &messages,
            compaction: compaction.as_ref(),
            tools: &tools,
        });
        if self.settings.auto_compact && estimated >= self.settings.effective_context_limit() {
            self.budget
                .check_wall_time(state.meta.run_id, self.clock.now_ms())?;
            self.check_model_usage_budgets(state.meta.run_id)?;
            let compaction_model = self.settings.default_model.clone();
            let policy = self.compaction_policy(tools.clone());
            let started = Instant::now();
            match self
                .compaction
                .compact(
                    CompactionRequest {
                        session_id: session.id.clone(),
                        instructions: None,
                        policy,
                    },
                    cancel,
                )
                .await
            {
                Ok(Some(outcome)) => {
                    let estimate = self
                        .record_model_cost(
                            state,
                            ModelCallKind::Compaction,
                            &compaction_model,
                            outcome.summary_usage,
                            elapsed_ms(started),
                        )
                        .await?;
                    self.budget.record_model_usage(
                        state.meta.run_id,
                        usage_update(outcome.summary_usage, estimate.total_cost_micros),
                    )?;
                    compaction = self.compactions.latest_compaction(&session.id).await?;
                    messages = self.messages.list_messages(&session.id).await?;
                    self.telemetry.counter(AUTO_COMPACTION_METRIC, 1, &[]);
                }
                Ok(None) => {}
                Err(CompactionError::Cancelled) => return Err(HarnessError::Cancelled),
                Err(error) => return Err(HarnessError::Compaction(error)),
            }
        }
        let projection = self.context.assemble(&ContextRequest {
            system_prompt: &self.settings.system_prompt,
            messages: &messages,
            compaction: compaction.as_ref(),
            tools: &tools,
        });
        Ok((projection, tools))
    }

    async fn complete_model(
        &self,
        state: &LoopState<'_>,
        request: ChatRequest,
        cancel: watch::Receiver<bool>,
    ) -> Result<ChatResponse, HarnessError> {
        let model = request.model.clone();
        let span = self.telemetry.span(
            SpanSpec::new(MODEL_CALL_SPAN).with_attribute(TELEMETRY_MODEL_ATTR, model.clone()),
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
        state: &LoopState<'_>,
        request: ChatRequest,
        cancel: watch::Receiver<bool>,
        model: &str,
        started: Instant,
    ) -> Result<ChatResponse, HarnessError> {
        self.budget
            .check_wall_time(state.meta.run_id, self.clock.now_ms())?;
        self.check_model_usage_budgets(state.meta.run_id)?;
        let budget = self.budget.snapshot(state.meta.run_id, self.clock.now_ms());
        let remaining = budget
            .limits
            .max_wall_time_ms
            .saturating_sub(budget.usage.elapsed_ms);
        if remaining == 0 {
            return Err(BudgetExceeded::new(
                BudgetKind::WallTimeMs,
                budget.usage.elapsed_ms,
                budget.limits.max_wall_time_ms,
            )
            .into());
        }
        let provider_result = tokio::time::timeout(
            Duration::from_millis(remaining),
            self.provider.complete(request, cancel),
        )
        .await;
        let response = match provider_result {
            Ok(Ok(response)) => response,
            Ok(Err(ProviderError::Cancelled)) => return Err(HarnessError::Cancelled),
            Ok(Err(error)) => return Err(HarnessError::Provider(error)),
            Err(_) => {
                return Err(BudgetExceeded::new(
                    BudgetKind::WallTimeMs,
                    budget.limits.max_wall_time_ms,
                    budget.limits.max_wall_time_ms,
                )
                .into());
            }
        };
        let latency_ms = elapsed_ms(started);
        let attrs = [(TELEMETRY_MODEL_ATTR, model)];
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

    fn check_model_usage_budgets(
        &self,
        run_id: &str,
    ) -> Result<(), crate::harness::budget::BudgetExceeded> {
        for kind in [
            BudgetKind::TotalTokens,
            BudgetKind::OutputTokens,
            BudgetKind::CostMicros,
        ] {
            self.budget.check_limit(run_id, kind)?;
        }
        Ok(())
    }

    async fn record_model_cost(
        &self,
        state: &LoopState<'_>,
        kind: ModelCallKind,
        model: &str,
        usage: TokenUsage,
        latency_ms: u64,
    ) -> Result<CostEstimate, HarnessError> {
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
        self.messages
            .append_message(MessageDraft::assistant(
                state.session.id.clone(),
                content.clone(),
                reasoning,
                Vec::new(),
            ))
            .await?;
        self.append_event(
            &state.session.id,
            EventKind::AssistantMessage,
            json!({
                event_payload::RUN_ID: state.meta.run_id,
                event_payload::TURN_ID: state.meta.turn_id,
                event_payload::CONTENT: content.as_str(),
            }),
        )
        .await?;
        run.record_model_response(Vec::new(), Some(content))?;
        let snapshot = self.build_snapshot(state.meta, run, Vec::new());
        self.save_snapshot(snapshot).await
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

fn to_message_reasoning(blocks: &[ReasoningBlock]) -> Vec<oc_protocol::MessageReasoningBlock> {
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

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn usage_update(usage: TokenUsage, cost_micros: u64) -> BudgetUsageUpdate {
    BudgetUsageUpdate {
        total_tokens: usage.input_tokens.saturating_add(usage.output_tokens),
        output_tokens: usage.output_tokens,
        cost_micros,
    }
}
