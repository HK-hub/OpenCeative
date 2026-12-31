//! Turn 生命周期：内部编排、单轮执行与目标续跑。
//!
//! - `entry`：对外的普通/附件/cwd 覆盖/注入/预分配标识/Inbox 批次入口；
//! - `start`：Hook、批量用户消息/Inbox 投递、自动检查点、TurnStarted 持久化；
//! - `finish`：成功/取消/失败事件、快照、Stop Hook 与 Inbox 暂停收尾；
//! - `goal_driver`：turn 结束后的目标记账（tokens/轮次/无进展）。

mod entry;
mod finish;
mod goal_driver;
mod inbox;
mod request;
mod start;
mod start_hooks;

use std::sync::Arc;
use std::time::Instant;

use oc_agent::{AgentRun, AgentRunConfig};
use oc_protocol::{MessageAttachment, Session, TurnStartResult};
use tokio::sync::watch;

use crate::domain::error::StoreError;
use crate::harness::budget::BudgetLimits;
use crate::harness::error::HarnessError;
use crate::harness::goal::render_goal_continuation;
use crate::harness::hooks::HookScope;
use crate::harness::recovery::RecoveryState;
use crate::harness::settings::HarnessSettings;
use crate::harness::telemetry::{ATTR_SESSION_ID, SpanSpec};

use super::loop_runner::LoopState;
use super::state_machine::StateMachineAgentLoop;
use super::types::{TurnIdentifiers, TurnMeta};
use goal_driver::SingleTurnOutcome;
use request::{SingleTurnRequest, TurnInvocation, resolve_effective_cwd};

const TURN_SPAN: &str = "turn";
const TURN_LATENCY_METRIC: &str = "turn.latency_ms";

impl StateMachineAgentLoop {
    async fn run_turn_internal(
        &self,
        session_id: &str,
        invocation: TurnInvocation,
        cancel: watch::Receiver<bool>,
    ) -> Result<TurnStartResult, HarnessError> {
        validate_attachments(&invocation.attachments)?;
        let session = self
            .sessions
            .get_session(session_id)
            .await?
            .ok_or_else(|| StoreError::SessionNotFound(session_id.to_owned()))?;
        let resolved = self
            .scope_resolver
            .resolve(&session, self.settings.snapshot())
            .await?;
        let settings = resolved.settings;
        settings.validate()?;
        let allowed_tools = resolved.allowed_tools;
        let effective_cwd = resolve_effective_cwd(&session.cwd, invocation.cwd_override)?;
        let model_policy = invocation.model_policy;
        let mut pending_prompt = invocation.prompt;
        let mut pending_attachments = invocation.attachments;
        let mut pending_identifiers = invocation.identifiers;
        let mut pending_from_inbox = invocation.from_inbox;
        loop {
            let outcome = self
                .run_single_turn(SingleTurnRequest {
                    session: &session,
                    settings: &settings,
                    allowed_tools: allowed_tools.clone(),
                    cwd: &effective_cwd,
                    prompt: pending_prompt.take(),
                    attachments: std::mem::take(&mut pending_attachments),
                    from_inbox: pending_from_inbox,
                    model_policy: model_policy.clone(),
                    identifiers: pending_identifiers.take(),
                    cancel: cancel.clone(),
                })
                .await;
            pending_from_inbox = false;
            let Some(next_prompt) = self
                .next_goal_prompt(&session, &settings, &outcome, &cancel)
                .await
            else {
                return outcome.result;
            };
            pending_prompt = Some(next_prompt);
        }
    }

    async fn next_goal_prompt(
        &self,
        session: &Session,
        settings: &HarnessSettings,
        outcome: &SingleTurnOutcome,
        cancel: &watch::Receiver<bool>,
    ) -> Option<String> {
        let decision = self.account_goal_turn(session, settings, outcome).await?;
        if !self
            .goal_continuation
            .should_continue(&decision, &settings.goal)
            || *cancel.borrow()
        {
            return None;
        }
        decision.goal.as_ref().map(render_goal_continuation)
    }

    fn init_run(
        &self,
        session_id: &str,
        settings: &HarnessSettings,
        identifiers: Option<TurnIdentifiers>,
    ) -> Result<(String, String, AgentRun, BudgetLimits), HarnessError> {
        let TurnIdentifiers { run_id, turn_id } = identifiers.unwrap_or_else(|| TurnIdentifiers {
            run_id: self.ids.new_id(),
            turn_id: self.ids.new_id(),
        });
        let config = AgentRunConfig::from_settings(&run_id, session_id, &turn_id, &settings.agent)?;
        let limits = BudgetLimits::from_agent_settings(&settings.agent);
        Ok((run_id, turn_id, AgentRun::new(config), limits))
    }

    async fn run_single_turn(&self, mut request: SingleTurnRequest<'_>) -> SingleTurnOutcome {
        let session_id = request.session.id.as_str();
        let (run_id, turn_id, mut run, limits) =
            match self.init_run(session_id, request.settings, request.identifiers.take()) {
                Ok(initialized) => initialized,
                Err(error) => {
                    return SingleTurnOutcome {
                        result: Err(error),
                        tokens_used: 0,
                        requests_used: 0,
                        active_time_ms: 0,
                        progress: false,
                    };
                }
            };
        let meta = TurnMeta {
            session_id,
            run_id: &run_id,
            turn_id: &turn_id,
        };
        let span = self
            .telemetry
            .span(SpanSpec::new(TURN_SPAN).with_attribute(ATTR_SESSION_ID, session_id));
        let started = Instant::now();
        self.budget.begin_run(&run_id, limits, self.clock.now_ms());
        let (result, progress_tool_calls, effective_model) =
            self.execute_turn(&mut request, meta, &mut run).await;
        self.telemetry.histogram_ms(
            TURN_LATENCY_METRIC,
            started.elapsed().as_secs_f64() * 1_000.0,
            &[],
        );
        let finish_scope = HookScope::for_session(
            request.session,
            self.provider.as_ref(),
            meta.run_id,
            meta.turn_id,
            request.cwd,
            Some(&effective_model),
        );
        let outcome = self
            .finish_turn(meta, &mut run, result, span, &finish_scope)
            .await;
        let tokens_used = self
            .budget
            .snapshot(&run_id, self.clock.now_ms())
            .usage
            .total_tokens;
        let requests_used = u64::from(run.model_calls());
        self.budget.clear(&run_id);
        SingleTurnOutcome {
            result: outcome,
            tokens_used,
            requests_used,
            active_time_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            progress: progress_tool_calls > 0,
        }
    }

    async fn execute_turn(
        &self,
        request: &mut SingleTurnRequest<'_>,
        meta: TurnMeta<'_>,
        run: &mut AgentRun,
    ) -> (Result<TurnStartResult, HarnessError>, u32, String) {
        let cancel = request.cancel.clone();
        let model = request
            .model_policy
            .as_ref()
            .map(|policy| policy.model.clone())
            .unwrap_or_else(|| request.settings.default_model.clone());
        let cwd_context = self
            .observe_cwd_changed(request.session, meta, request.cwd, &model)
            .await;
        let start_scope = HookScope::for_session(
            request.session,
            self.provider.as_ref(),
            meta.run_id,
            meta.turn_id,
            request.cwd,
            Some(&model),
        );
        match self
            .start_turn(
                meta,
                &start_scope,
                start::StartTurnInput {
                    prompt: request.prompt.take(),
                    attachments: std::mem::take(&mut request.attachments),
                    from_inbox: request.from_inbox,
                    top_level: request.session.parent_session_id.is_none()
                        && request.session.delegation_depth == 0,
                },
                request.cwd,
                run,
                request.settings,
            )
            .await
        {
            Ok(mut hook_context) => {
                for context in cwd_context {
                    if !hook_context.contains(&context) {
                        hook_context.push(context);
                    }
                }
                let recovery = RecoveryState::new(
                    request
                        .model_policy
                        .as_ref()
                        .map(|policy| policy.model.clone())
                        .unwrap_or_else(|| request.settings.default_model.clone()),
                );
                let mut state = LoopState {
                    session: request.session,
                    meta,
                    pending_tool_calls: Vec::new(),
                    completed_tool_calls: Vec::new(),
                    hook_context,
                    cwd: request.cwd.to_path_buf(),
                    settings: Arc::clone(request.settings),
                    recovery,
                    allowed_tools: request.allowed_tools.clone(),
                    instruction_dirs: std::collections::BTreeSet::new(),
                    transient_seq: 0,
                    active_skills: Vec::new(),
                    tool_activation: Arc::new(crate::harness::tools::InMemoryToolActivation::new()),
                    progress_tool_calls: 0,
                    steer_boundary_ready: false,
                    model_policy: request.model_policy.clone(),
                    environment_event_emitted: false,
                    emitted_instruction_paths: std::collections::BTreeSet::new(),
                };
                let outcome = self.run_loop(&mut state, run, cancel).await;
                (
                    outcome,
                    state.progress_tool_calls,
                    state.effective_model().to_owned(),
                )
            }
            Err(error) => (Err(error), 0, model),
        }
    }
}

fn validate_attachments(attachments: &[MessageAttachment]) -> Result<(), HarnessError> {
    for attachment in attachments {
        attachment
            .validate()
            .map_err(HarnessError::InvalidAttachment)?;
    }
    Ok(())
}
