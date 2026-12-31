//! 模型响应持久化：文本答复落库、工具调用转票据与 Run 快照保存。

use oc_agent::AgentRun;
use oc_protocol::{EventKind, ToolCallSpec, ToolTicket};
use serde_json::json;

use crate::constants::event_payload;
use crate::domain::models::MessageDraft;
use crate::domain::repositories::with_unit_of_work;
use crate::harness::error::HarnessError;
use crate::harness::provider::{ChatResponse, ProviderToolCall, ReasoningBlock, ReasoningKind};
use crate::harness::tool_executor::arguments_digest;

use super::super::loop_runner::LoopState;
use super::super::state_machine::StateMachineAgentLoop;

impl StateMachineAgentLoop {
    pub(super) async fn finish_text_response(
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
        let mut updated_run = run.clone();
        updated_run.record_model_response(Vec::new(), Some(content))?;
        let snapshot = self.build_snapshot(state.meta, &updated_run, Vec::new());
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
        .await?;
        *run = updated_run;
        Ok(())
    }

    pub(super) async fn finish_tool_response(
        &self,
        state: &mut LoopState<'_>,
        run: &mut AgentRun,
        response: ChatResponse,
    ) -> Result<(), HarnessError> {
        let reasoning = to_message_reasoning(&response.reasoning);
        let content = response.content.unwrap_or_default();
        let tool_calls = response.tool_calls;
        let specs = tool_calls.iter().map(tool_call_spec).collect();
        let draft = MessageDraft::assistant(state.session.id.clone(), content, reasoning, specs);
        let tickets = self.build_tickets(state, &tool_calls)?;
        let mut updated_run = run.clone();
        updated_run.record_model_response(tickets, None)?;
        let pending = tool_calls.clone();
        let snapshot = self.build_snapshot(state.meta, &updated_run, pending);
        with_unit_of_work(
            &*self.unit_of_work,
            async |repos| -> Result<(), HarnessError> {
                repos.messages.append_message(draft).await?;
                repos.run_snapshots.save(snapshot).await?;
                Ok(())
            },
        )
        .await?;
        *run = updated_run;
        state.pending_tool_calls = tool_calls;
        Ok(())
    }

    fn build_tickets(
        &self,
        state: &LoopState<'_>,
        calls: &[ProviderToolCall],
    ) -> Result<Vec<ToolTicket>, HarnessError> {
        calls
            .iter()
            .enumerate()
            .map(|(index, call)| {
                let call_index = u32::try_from(index)
                    .map_err(|_| HarnessError::Internal("工具调用数量超过 u32 上限".to_owned()))?;
                if let Some(ticket) = state.prefetched_tickets.get(&call_index) {
                    return Ok(ticket.clone());
                }
                Ok(ToolTicket {
                    id: self.ids.new_id(),
                    run_id: state.meta.run_id.to_owned(),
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

pub(in crate::harness::driver) fn to_message_reasoning(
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
