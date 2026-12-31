//! 工具批次执行与结果应用：串行/并发批次都按 ticket 顺序落库并推进状态机。

use std::sync::Arc;

use futures_util::stream::{self, StreamExt};
use oc_agent::{AgentRun, ToolResult};
use oc_protocol::{EventKind, ToolTicket};
use serde_json::json;
use tokio::sync::watch;

use crate::constants::event_payload;
use crate::domain::models::MessageDraft;
use crate::harness::error::HarnessError;
use crate::harness::hooks::ToolBatchItemPayload;
use crate::harness::provider::ProviderToolCall;
use crate::harness::tool_executor::{ToolExecutionRecord, arguments_digest};

use super::super::hook_events::push_hook_context;
use super::super::loop_runner::LoopState;
use super::super::state_machine::StateMachineAgentLoop;
use super::request::pending_tool_calls_except;

const MISSING_PROVIDER_CALL: &str = "工具 ticket 缺少对应的 Provider 调用";
const CACHED_STARTED_STATUS: &str = "ok";

type PreparedBatchItem = (
    ToolTicket,
    ProviderToolCall,
    bool,
    Result<ToolExecutionRecord, HarnessError>,
);

impl StateMachineAgentLoop {
    pub(super) async fn execute_ticket(
        &self,
        state: &mut LoopState<'_>,
        run: &mut AgentRun,
        ticket: ToolTicket,
        cancel: watch::Receiver<bool>,
    ) -> Result<ToolBatchItemPayload, HarnessError> {
        let call = provider_call(state, ticket.call_index)?;
        if let Some(record) = state.prefetched_tool_results.remove(&ticket.call_index) {
            self.record_cached_tool_started(state, &call).await?;
            return self
                .apply_tool_result(state, run, ticket, call, record)
                .await;
        }
        let request = self.build_tool_request(state, &ticket, &call);
        let record = self.executor.execute(request, cancel).await?;
        self.apply_tool_result(state, run, ticket, call, record)
            .await
    }

    pub(super) async fn execute_parallel_batch(
        &self,
        state: &mut LoopState<'_>,
        run: &mut AgentRun,
        tickets: &[ToolTicket],
        batch: &[usize],
        cancel: watch::Receiver<bool>,
    ) -> Result<Vec<ToolBatchItemPayload>, HarnessError> {
        let mut slots: Vec<Option<PreparedBatchItem>> = (0..batch.len()).map(|_| None).collect();
        let mut futures = Vec::new();
        for (position, index) in batch.iter().enumerate() {
            let ticket = tickets[*index].clone();
            let call = provider_call(state, ticket.call_index)?;
            if let Some(record) = state.prefetched_tool_results.remove(&ticket.call_index) {
                slots[position] = Some((ticket, call, true, Ok(record)));
                continue;
            }
            let request = self.build_tool_request(state, &ticket, &call);
            let cancel = cancel.clone();
            let executor = Arc::clone(&self.executor);
            futures.push(async move {
                let record = executor.execute(request, cancel).await;
                (position, ticket, call, record)
            });
        }
        // `buffered` 保证并发上限与输出顺序：结果顺序始终与 batch 顺序一致。
        let executed = stream::iter(futures)
            .buffered(batch.len())
            .collect::<Vec<_>>()
            .await;
        for (position, ticket, call, record) in executed {
            slots[position] = Some((ticket, call, false, record));
        }
        let mut items = Vec::with_capacity(batch.len());
        for slot in slots {
            let (ticket, call, cached, record) =
                slot.ok_or_else(|| HarnessError::Internal(MISSING_PROVIDER_CALL.to_owned()))?;
            if cached {
                self.record_cached_tool_started(state, &call).await?;
            }
            items.push(
                self.apply_tool_result(state, run, ticket, call, record?)
                    .await?,
            );
        }
        Ok(items)
    }

    async fn record_cached_tool_started(
        &self,
        state: &LoopState<'_>,
        call: &ProviderToolCall,
    ) -> Result<(), HarnessError> {
        let payload = json!({
            event_payload::RUN_ID: state.meta.run_id,
            event_payload::TURN_ID: state.meta.turn_id,
            event_payload::TOOL_CALL_ID: call.id.as_str(),
            event_payload::TOOL_NAME: call.name.as_str(),
            event_payload::STATUS: CACHED_STARTED_STATUS,
        });
        self.append_event(&state.session.id, EventKind::ToolCallStarted, payload)
            .await
    }

    async fn apply_tool_result(
        &self,
        state: &mut LoopState<'_>,
        run: &mut AgentRun,
        ticket: ToolTicket,
        call: ProviderToolCall,
        record: ToolExecutionRecord,
    ) -> Result<ToolBatchItemPayload, HarnessError> {
        let item = batch_item(&call, &record);
        let fingerprint = tool_fingerprint(&call);
        let mut updated_run = run.clone();
        updated_run.record_tool_result(ToolResult {
            ticket_id: ticket.id,
            output: record.output.content.clone(),
            is_error: record.output.is_error,
        })?;
        let pending = pending_tool_calls_except(state, &call.id);
        let snapshot = self.build_snapshot(state.meta, &updated_run, pending);
        let event = tool_completed_event(state, &call, &record);
        let draft = MessageDraft::tool(
            state.session.id.clone(),
            record.output.content.clone(),
            call.id.clone(),
        )
        .with_attachments(record.output.attachments.clone());
        self.persist_tool_result(draft, snapshot, event).await?;
        *run = updated_run;
        state.completed_tool_calls.push(call.id.clone());
        self.apply_persisted_effects(state, &call, &record).await;
        let failure_attempts = self.note_tool_outcome(state, &fingerprint, record.output.is_error);
        self.finish_tool_outcome(state, &call.name, failure_attempts)
            .await?;
        Ok(item)
    }

    async fn apply_persisted_effects(
        &self,
        state: &mut LoopState<'_>,
        call: &ProviderToolCall,
        record: &ToolExecutionRecord,
    ) {
        push_hook_context(state, &record.hook_context);
        if call.name != oc_protocol::tools::GET_GOAL {
            state.progress_tool_calls = state.progress_tool_calls.saturating_add(1);
        }
        self.record_instruction_hints(state, &call.arguments).await;
        self.activate_skill_if_loaded(state, call, record.output.is_error)
            .await;
    }
}

fn provider_call(state: &LoopState<'_>, call_index: u32) -> Result<ProviderToolCall, HarnessError> {
    state
        .pending_tool_calls
        .get(call_index as usize)
        .cloned()
        .ok_or_else(|| HarnessError::Internal(MISSING_PROVIDER_CALL.to_owned()))
}

fn batch_item(call: &ProviderToolCall, record: &ToolExecutionRecord) -> ToolBatchItemPayload {
    ToolBatchItemPayload {
        tool_name: call.name.clone(),
        tool_input: serde_json::from_str(&call.arguments).unwrap_or(serde_json::Value::Null),
        tool_use_id: call.id.clone(),
        is_error: record.output.is_error,
        tool_output: Some(record.output.content.clone()),
    }
}

fn tool_fingerprint(call: &ProviderToolCall) -> String {
    format!("{}:{}", call.name, arguments_digest(&call.arguments))
}

fn tool_completed_event(
    state: &LoopState<'_>,
    call: &ProviderToolCall,
    record: &ToolExecutionRecord,
) -> serde_json::Value {
    serde_json::json!({
        event_payload::RUN_ID: state.meta.run_id,
        event_payload::TURN_ID: state.meta.turn_id,
        event_payload::TOOL_CALL_ID: call.id.as_str(),
        event_payload::TOOL_NAME: call.name.as_str(),
        event_payload::STATUS: record.status.as_str(),
    })
}
