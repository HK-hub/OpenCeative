//! 工具步：按 ticket 顺序执行工具、回写工具消息并推进状态机快照。

use std::path::PathBuf;

use oc_agent::{AgentRun, ToolResult};
use oc_protocol::{MessageRole, Session, ToolTicket};
use tokio::sync::watch;

use crate::config_system::EffectiveScope;
use crate::harness::error::HarnessError;
use crate::harness::policy::PolicyScope;
use crate::harness::provider::ProviderToolCall;
use crate::harness::tool_executor::ToolExecutionRequest;

use super::loop_runner::LoopState;
use super::state_machine::StateMachineAgentLoop;
use super::types::TurnMeta;

const MISSING_PROVIDER_CALL: &str = "工具 ticket 缺少对应的 Provider 调用";

impl StateMachineAgentLoop {
    pub(super) async fn tool_step(
        &self,
        state: &mut LoopState<'_>,
        run: &mut AgentRun,
        tickets: Vec<ToolTicket>,
        cancel: watch::Receiver<bool>,
    ) -> Result<(), HarnessError> {
        for ticket in tickets {
            if *cancel.borrow() {
                return Err(HarnessError::Cancelled);
            }
            self.execute_ticket(state, run, ticket, cancel.clone())
                .await?;
        }
        state.pending_tool_calls.clear();
        Ok(())
    }

    async fn execute_ticket(
        &self,
        state: &mut LoopState<'_>,
        run: &mut AgentRun,
        ticket: ToolTicket,
        cancel: watch::Receiver<bool>,
    ) -> Result<(), HarnessError> {
        let call = state
            .pending_tool_calls
            .get(ticket.call_index as usize)
            .cloned()
            .ok_or_else(|| HarnessError::Internal(MISSING_PROVIDER_CALL.to_owned()))?;
        let request = self.build_tool_request(state.session, state.meta, &ticket, &call);
        let record = self.executor.execute(request, cancel).await?;
        self.messages
            .append_message(
                &state.session.id,
                MessageRole::Tool,
                record.output.content.clone(),
                Vec::new(),
                Some(call.id.clone()),
            )
            .await?;
        run.record_tool_result(ToolResult {
            ticket_id: ticket.id,
            output: record.output.content,
            is_error: record.output.is_error,
        })?;
        state
            .pending_tool_calls
            .retain(|pending| pending.id != call.id);
        let pending = state.pending_tool_calls.clone();
        let snapshot = self.build_snapshot(state.meta, run, pending);
        self.save_snapshot(snapshot).await
    }

    fn build_tool_request(
        &self,
        session: &Session,
        meta: TurnMeta<'_>,
        ticket: &ToolTicket,
        call: &ProviderToolCall,
    ) -> ToolExecutionRequest {
        let policy_scope = PolicyScope {
            project_id: Some(session.project_id.clone()),
            mode: None,
            agent_profile: None,
            session_id: Some(session.id.clone()),
        };
        let effective_scope = EffectiveScope {
            project_id: Some(session.project_id.clone()),
            mode: None,
            agent_profile: None,
            session_id: Some(session.id.clone()),
        };
        ToolExecutionRequest {
            session_id: session.id.clone(),
            cwd: PathBuf::from(&session.cwd),
            run_id: meta.run_id.to_owned(),
            turn_id: meta.turn_id.to_owned(),
            call_index: ticket.call_index,
            call: call.clone(),
            policy_scope,
            effective_scope,
            controller_epoch: session
                .controller
                .as_ref()
                .map(|controller| controller.lease_epoch),
        }
    }
}
