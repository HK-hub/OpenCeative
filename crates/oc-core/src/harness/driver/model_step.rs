//! 模型步：上下文准备、自动压缩、Provider 调用与响应落库。

use std::time::Instant;

use oc_agent::AgentRun;
use oc_protocol::{EventKind, MessageRole, Session, ToolCallSpec, ToolTicket};
use serde_json::json;
use tokio::sync::watch;

use crate::constants::event_payload;
use crate::harness::compaction::{CompactionError, CompactionRequest};
use crate::harness::context::{ContextProjection, ContextRequest};
use crate::harness::error::HarnessError;
use crate::harness::provider::{
    ChatRequest, ChatResponse, ProviderError, ProviderToolCall, ToolDefinition,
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
        let (projection, tools) = self
            .prepare_model_context(state.session, cancel.clone())
            .await?;
        let request = ChatRequest {
            model: self.settings.default_model.clone(),
            messages: projection.messages,
            tools,
        };
        let response = self.complete_model(request, cancel).await?;
        if response.tool_calls.is_empty() {
            self.finish_text_response(state, run, response).await
        } else {
            self.finish_tool_response(state, run, response).await
        }
    }

    async fn prepare_model_context(
        &self,
        session: &Session,
        cancel: watch::Receiver<bool>,
    ) -> Result<(ContextProjection, Vec<ToolDefinition>), HarnessError> {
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
            let compaction_model = self.settings.default_model.clone();
            let policy = self.compaction_policy(tools.clone());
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
                    self.cost_recorder
                        .record(&compaction_model, outcome.summary_usage);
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
        request: ChatRequest,
        cancel: watch::Receiver<bool>,
    ) -> Result<ChatResponse, HarnessError> {
        let model = request.model.clone();
        let span = self.telemetry.span(
            SpanSpec::new(MODEL_CALL_SPAN).with_attribute(TELEMETRY_MODEL_ATTR, model.clone()),
        );
        let started = Instant::now();
        match self.provider.complete(request, cancel).await {
            Ok(response) => {
                let attrs = [(TELEMETRY_MODEL_ATTR, model.as_str())];
                self.telemetry.histogram_ms(
                    MODEL_LATENCY_METRIC,
                    started.elapsed().as_secs_f64() * 1_000.0,
                    &attrs,
                );
                self.telemetry
                    .counter(TOKENS_INPUT_METRIC, response.usage.input_tokens, &attrs);
                self.telemetry
                    .counter(TOKENS_OUTPUT_METRIC, response.usage.output_tokens, &attrs);
                self.cost_recorder.record(&model, response.usage);
                span.finish(SpanStatus::Ok);
                Ok(response)
            }
            Err(ProviderError::Cancelled) => {
                span.finish(SpanStatus::Error(CANCELLED_REASON.to_owned()));
                Err(HarnessError::Cancelled)
            }
            Err(error) => {
                span.finish(SpanStatus::Error(error.failure_kind_name().to_owned()));
                Err(HarnessError::Provider(error))
            }
        }
    }

    async fn finish_text_response(
        &self,
        state: &LoopState<'_>,
        run: &mut AgentRun,
        response: ChatResponse,
    ) -> Result<(), HarnessError> {
        let content = response.content.unwrap_or_default();
        if content.trim().is_empty() {
            return Err(HarnessError::EmptyModelResponse);
        }
        self.messages
            .append_message(
                &state.session.id,
                MessageRole::Assistant,
                content.clone(),
                Vec::new(),
                None,
            )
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
        let content = response.content.unwrap_or_default();
        let tool_calls = response.tool_calls;
        let specs = tool_calls.iter().map(tool_call_spec).collect();
        self.messages
            .append_message(
                &state.session.id,
                MessageRole::Assistant,
                content,
                specs,
                None,
            )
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
