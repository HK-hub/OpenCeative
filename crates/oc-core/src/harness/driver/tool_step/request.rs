//! 工具执行请求构造：作用域、策略、步骤工具快照绑定与待完成调用集合。

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use oc_protocol::{Session, ToolTicket};

use crate::config_system::EffectiveScope;
use crate::harness::model_policy::ModelExecutionPolicy;
use crate::harness::policy::PolicyScope;
use crate::harness::provider::ProviderToolCall;
use crate::harness::settings::HarnessSettings;
use crate::harness::tool_executor::{ToolBinding, ToolEventPolicy, ToolExecutionRequest};
use crate::harness::tools::{StepToolCatalog, ToolActivation};

use super::super::loop_runner::LoopState;
use super::super::state_machine::StateMachineAgentLoop;

/// 模型步内可克隆复用的工具请求工厂：在流式阶段与正常执行阶段生成一致请求。
#[derive(Clone)]
pub(in crate::harness::driver) struct ToolRequestFactory {
    session_id: String,
    project_id: String,
    mode: String,
    agent_profile: Option<String>,
    cwd: PathBuf,
    additional_dirs: Vec<PathBuf>,
    run_id: String,
    turn_id: String,
    controller_epoch: Option<u64>,
    allowed_tools: Option<Arc<BTreeSet<String>>>,
    step_tools: Option<Arc<StepToolCatalog>>,
    tool_activation: Arc<dyn ToolActivation>,
    delegation_depth: u32,
    settings: Arc<HarnessSettings>,
    model_policy: ModelExecutionPolicy,
    provider: Option<String>,
    protocol: Option<String>,
}

impl ToolRequestFactory {
    /// 当前 run 标识（流式推测票据使用）。
    pub(in crate::harness::driver) fn run_id(&self) -> &str {
        &self.run_id
    }

    /// 使用固定快照构造单个工具执行请求。
    pub(in crate::harness::driver) fn build(
        &self,
        ticket: &ToolTicket,
        call: &ProviderToolCall,
    ) -> ToolExecutionRequest {
        let tool_binding = self
            .step_tools
            .as_ref()
            .and_then(|catalog| catalog.get(&call.name))
            .map(ToolBinding::Pinned)
            .unwrap_or(ToolBinding::Unavailable);
        ToolExecutionRequest {
            session_id: self.session_id.clone(),
            cwd: self.cwd.clone(),
            additional_dirs: self.additional_dirs.clone(),
            run_id: self.run_id.clone(),
            turn_id: self.turn_id.clone(),
            call_index: ticket.call_index,
            call: call.clone(),
            tool_binding,
            policy_scope: PolicyScope {
                project_id: Some(self.project_id.clone()),
                mode: Some(self.mode.clone()),
                agent_profile: self.agent_profile.clone(),
                session_id: Some(self.session_id.clone()),
            },
            effective_scope: EffectiveScope {
                project_id: Some(self.project_id.clone()),
                mode: Some(self.mode.clone()),
                agent_profile: self.agent_profile.clone(),
                session_id: Some(self.session_id.clone()),
            },
            controller_epoch: self.controller_epoch,
            allowed_tools: self.allowed_tools.clone(),
            tool_activation: Arc::clone(&self.tool_activation),
            delegation_depth: self.delegation_depth,
            settings: Arc::clone(&self.settings),
            current_model_policy: Some(self.model_policy.clone()),
            provider: self.provider.clone(),
            protocol: self.protocol.clone(),
            event_policy: ToolEventPolicy::RecordStarted,
        }
    }
}

impl StateMachineAgentLoop {
    pub(in crate::harness::driver) fn tool_request_factory(
        &self,
        state: &LoopState<'_>,
    ) -> ToolRequestFactory {
        let session: &Session = state.session;
        let (provider, protocol) = self.provider_identity();
        ToolRequestFactory {
            session_id: session.id.clone(),
            project_id: session.project_id.clone(),
            mode: session.mode.clone(),
            agent_profile: session.agent_profile.clone(),
            cwd: state.cwd.clone(),
            additional_dirs: session.additional_dirs.iter().map(PathBuf::from).collect(),
            run_id: state.meta.run_id.to_owned(),
            turn_id: state.meta.turn_id.to_owned(),
            controller_epoch: session
                .controller
                .as_ref()
                .map(|controller| controller.lease_epoch),
            allowed_tools: state
                .effective_allowed_tools()
                .map(|names| Arc::new(names.into_iter().collect::<BTreeSet<_>>())),
            step_tools: state.step_tools.clone(),
            tool_activation: Arc::clone(&state.tool_activation),
            delegation_depth: session.delegation_depth,
            settings: Arc::clone(&state.settings),
            model_policy: state.current_model_policy(),
            provider,
            protocol,
        }
    }

    pub(super) fn build_tool_request(
        &self,
        state: &LoopState<'_>,
        ticket: &ToolTicket,
        call: &ProviderToolCall,
    ) -> ToolExecutionRequest {
        self.tool_request_factory(state).build(ticket, call)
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
