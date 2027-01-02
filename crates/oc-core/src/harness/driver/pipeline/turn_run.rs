//! 单轮执行：启动/循环/收尾阶段计时、`AgentRun` 状态机推进与 Hook 作用域构造。

use std::sync::Arc;
use std::time::Instant;

use oc_agent::AgentRun;
use oc_protocol::{MessageAttachment, Session, TurnStartResult};
use tokio::sync::watch;

use crate::harness::error::HarnessError;
use crate::harness::hooks::HookScope;
use crate::harness::model_policy::ModelExecutionPolicy;
use crate::harness::recovery::RecoveryState;
use crate::harness::settings::HarnessSettings;
use crate::harness::telemetry::{ATTR_SESSION_ID, SpanSpec};

use super::super::loop_runner::LoopState;
use super::super::turn_lifecycle::{SingleTurnOutcome, StartTurnInput};
use super::super::types::{TurnIdentifiers, TurnMeta};
use super::stage::{StageTimer, TurnStage};
use super::{TURN_LATENCY_METRIC, TURN_SPAN, TurnPipeline};

pub(super) struct SingleTurnRequest<'a> {
    pub(super) session: &'a Session,
    pub(super) settings: &'a Arc<HarnessSettings>,
    pub(super) allowed_tools: Option<Vec<String>>,
    pub(super) cwd: &'a std::path::Path,
    pub(super) prompt: Option<String>,
    pub(super) attachments: Vec<MessageAttachment>,
    pub(super) from_inbox: bool,
    pub(super) resolve_input: bool,
    pub(super) model_policy: Option<ModelExecutionPolicy>,
    pub(super) identifiers: Option<TurnIdentifiers>,
    pub(super) cancel: watch::Receiver<bool>,
}

impl TurnPipeline<'_> {
    pub(super) async fn run_single_turn(
        &self,
        mut request: SingleTurnRequest<'_>,
    ) -> SingleTurnOutcome {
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
            .agent
            .telemetry
            .span(SpanSpec::new(TURN_SPAN).with_attribute(ATTR_SESSION_ID, session_id));
        let started = Instant::now();
        self.agent
            .budget
            .begin_run(&run_id, limits, self.agent.clock.now_ms());
        let (result, progress_tool_calls, effective_model) =
            self.execute_turn(&mut request, meta, &mut run).await;
        self.agent.telemetry.histogram_ms(
            TURN_LATENCY_METRIC,
            started.elapsed().as_secs_f64() * 1_000.0,
            &[],
        );
        let finish_scope = HookScope::for_session(
            request.session,
            self.agent.provider.as_ref(),
            meta.run_id,
            meta.turn_id,
            request.cwd,
            Some(&effective_model),
        );
        let finish = StageTimer::start(self.agent, TurnStage::Finish);
        let outcome = self
            .agent
            .finish_turn(meta, &mut run, result, span, &finish_scope)
            .await;
        match &outcome {
            Ok(_) => finish.finish_ok(),
            Err(error) => finish.finish_error(error.failure_code()),
        }
        let tokens_used = self
            .agent
            .budget
            .snapshot(&run_id, self.agent.clock.now_ms())
            .usage
            .total_tokens;
        let requests_used = u64::from(run.model_calls());
        self.agent.budget.clear(&run_id);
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
            .agent
            .observe_cwd_changed(request.session, meta, request.cwd, &model)
            .await;
        let start_scope = HookScope::for_session(
            request.session,
            self.agent.provider.as_ref(),
            meta.run_id,
            meta.turn_id,
            request.cwd,
            Some(&model),
        );
        let start = StageTimer::start(self.agent, TurnStage::Start);
        let started = self
            .agent
            .start_turn(
                meta,
                &start_scope,
                StartTurnInput {
                    prompt: request.prompt.take(),
                    attachments: std::mem::take(&mut request.attachments),
                    from_inbox: request.from_inbox,
                    resolve_input: request.resolve_input,
                    additional_dirs: request
                        .session
                        .additional_dirs
                        .iter()
                        .map(std::path::PathBuf::from)
                        .collect(),
                    top_level: request.session.parent_session_id.is_none()
                        && request.session.delegation_depth == 0,
                },
                request.cwd,
                run,
                request.settings,
            )
            .await;
        let (mut hook_context, initial_skills) = match started {
            Ok(started) => {
                start.finish_ok();
                (started.hook_context, started.active_skills)
            }
            Err(error) => {
                start.finish_error(error.failure_code());
                return (Err(error), 0, model);
            }
        };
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
            started_tool_calls: std::collections::BTreeSet::new(),
            step_tools: None,
            step_runtime: None,
            hook_context,
            cwd: request.cwd.to_path_buf(),
            additional_dirs: request
                .session
                .additional_dirs
                .iter()
                .map(std::path::PathBuf::from)
                .collect(),
            settings: Arc::clone(request.settings),
            recovery,
            allowed_tools: request.allowed_tools.clone(),
            instruction_dirs: std::collections::BTreeSet::new(),
            transient_seq: 0,
            active_skills: initial_skills,
            tool_activation: Arc::new(crate::harness::tools::InMemoryToolActivation::new()),
            progress_tool_calls: 0,
            steer_boundary_ready: false,
            model_policy: request.model_policy.clone(),
            environment_event_emitted: false,
            emitted_instruction_paths: std::collections::BTreeSet::new(),
            prefetched_tickets: std::collections::BTreeMap::new(),
            prefetched_tool_results: std::collections::BTreeMap::new(),
            background_compaction: None,
        };
        let loop_timer = StageTimer::start(self.agent, TurnStage::Loop);
        let outcome = self.agent.run_loop(&mut state, run, cancel).await;
        match &outcome {
            Ok(_) => loop_timer.finish_ok(),
            Err(error) => loop_timer.finish_error(error.failure_code()),
        }
        (
            outcome,
            state.progress_tool_calls,
            state.effective_model().to_owned(),
        )
    }
}
