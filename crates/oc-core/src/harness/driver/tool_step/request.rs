//! 工具执行请求构造：作用域、策略、步骤工具快照绑定与待完成调用集合。

use std::sync::Arc;

use oc_protocol::{Session, ToolTicket};

use crate::config_system::EffectiveScope;
use crate::harness::policy::PolicyScope;
use crate::harness::provider::ProviderToolCall;
use crate::harness::tool_executor::{ToolBinding, ToolExecutionRequest};

use super::super::loop_runner::LoopState;
use super::super::state_machine::StateMachineAgentLoop;

impl StateMachineAgentLoop {
    pub(super) fn build_tool_request(
        &self,
        state: &LoopState<'_>,
        ticket: &ToolTicket,
        call: &ProviderToolCall,
    ) -> ToolExecutionRequest {
        let session = state.session;
        let allowed_tools = state
            .effective_allowed_tools()
            .map(|names| Arc::new(names.into_iter().collect::<std::collections::BTreeSet<_>>()));
        let (provider, protocol) = self.provider_identity();
        let tool_binding = state
            .step_tools
            .as_ref()
            .and_then(|catalog| catalog.get(&call.name))
            .map(ToolBinding::Pinned)
            .unwrap_or(ToolBinding::Unavailable);
        ToolExecutionRequest {
            session_id: session.id.clone(),
            cwd: state.cwd.clone(),
            run_id: state.meta.run_id.to_owned(),
            turn_id: state.meta.turn_id.to_owned(),
            call_index: ticket.call_index,
            call: call.clone(),
            tool_binding,
            policy_scope: policy_scope(session),
            effective_scope: effective_scope(session),
            controller_epoch: session
                .controller
                .as_ref()
                .map(|controller| controller.lease_epoch),
            allowed_tools,
            tool_activation: Arc::clone(&state.tool_activation),
            delegation_depth: session.delegation_depth,
            settings: Arc::clone(&state.settings),
            current_model_policy: Some(state.current_model_policy()),
            provider,
            protocol,
        }
    }
}

fn policy_scope(session: &Session) -> PolicyScope {
    PolicyScope {
        project_id: Some(session.project_id.clone()),
        mode: Some(session.mode.clone()),
        agent_profile: session.agent_profile.clone(),
        session_id: Some(session.id.clone()),
    }
}

fn effective_scope(session: &Session) -> EffectiveScope {
    EffectiveScope {
        project_id: Some(session.project_id.clone()),
        mode: Some(session.mode.clone()),
        agent_profile: session.agent_profile.clone(),
        session_id: Some(session.id.clone()),
    }
}

pub(super) fn pending_tool_calls_except(
    state: &LoopState<'_>,
    completed_call_id: &str,
) -> Vec<ProviderToolCall> {
    state
        .pending_tool_calls
        .iter()
        .filter(|pending| {
            pending.id != completed_call_id && !state.completed_tool_calls.contains(&pending.id)
        })
        .cloned()
        .collect()
}
