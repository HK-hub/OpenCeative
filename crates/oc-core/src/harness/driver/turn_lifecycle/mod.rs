//! Turn 生命周期：入口封装、单轮执行与目标续跑编排。
//!
//! - `start`：SessionStart/UserPromptSubmit Hook、用户消息与 TurnStarted 持久化；
//! - `finish`：成功/取消/失败事件、快照与 Stop Hook 收尾；
//! - `goal_driver`：turn 结束后的目标记账（tokens/轮次/无进展）。
//!
//! 目标续跑在同一 `TurnGuard` 内顺序执行：每轮都有独立 run/turn 标识、
//! 预算、事件与快照，避免释放会话锁后被其他客户端插入。

mod finish;
mod goal_driver;
mod start;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use oc_agent::{AgentRun, AgentRunConfig};
use oc_protocol::{MessageAttachment, Session, TurnStartResult};
use tokio::sync::watch;

use crate::domain::error::StoreError;
use crate::harness::budget::BudgetLimits;
use crate::harness::error::HarnessError;
use crate::harness::goal::render_goal_continuation;
use crate::harness::recovery::RecoveryState;
use crate::harness::settings::HarnessSettings;
use crate::harness::telemetry::{ATTR_SESSION_ID, SpanSpec};

use super::loop_runner::LoopState;
use super::state_machine::StateMachineAgentLoop;
use super::types::{TurnIdentifiers, TurnMeta};
use goal_driver::SingleTurnOutcome;

const TURN_SPAN: &str = "turn";
const TURN_LATENCY_METRIC: &str = "turn.latency_ms";

struct SingleTurnRequest<'a> {
    session: &'a Session,
    settings: &'a Arc<HarnessSettings>,
    allowed_tools: Option<Vec<String>>,
    cwd: &'a Path,
    prompt: Option<String>,
    attachments: Vec<MessageAttachment>,
    identifiers: Option<TurnIdentifiers>,
    cancel: watch::Receiver<bool>,
}

impl StateMachineAgentLoop {
    /// 执行一轮对话：用户输入 → 模型 → 工具/审批 → 模型 → 最终答复。
    pub async fn run_turn(
        &self,
        session_id: &str,
        prompt: String,
        cancel: watch::Receiver<bool>,
    ) -> Result<TurnStartResult, HarnessError> {
        self.run_turn_with_cwd(session_id, prompt, None, cancel)
            .await
    }

    /// 执行一轮带多模态附件的对话。
    pub async fn run_turn_with_attachments(
        &self,
        session_id: &str,
        prompt: String,
        attachments: Vec<MessageAttachment>,
        cancel: watch::Receiver<bool>,
    ) -> Result<TurnStartResult, HarnessError> {
        self.run_turn_internal(session_id, Some(prompt), attachments, None, cancel, None)
            .await
    }

    /// 执行一轮带 cwd 覆盖的对话（例如任务绑定的 worktree）。
    pub async fn run_turn_with_cwd(
        &self,
        session_id: &str,
        prompt: String,
        cwd_override: Option<PathBuf>,
        cancel: watch::Receiver<bool>,
    ) -> Result<TurnStartResult, HarnessError> {
        self.run_turn_internal(
            session_id,
            Some(prompt),
            Vec::new(),
            cwd_override,
            cancel,
            None,
        )
        .await
    }

    /// 执行一轮已由调用方注入输入消息的 turn（后台子代理完成通知等场景）。
    ///
    /// 不追加新的用户消息：调用方必须先向该会话写入通知消息；其余流程与
    /// [`Self::run_turn`] 一致，调用方需通过 `TurnRegistry` 取得单活 turn 守卫。
    pub async fn run_injected_turn(
        &self,
        session_id: &str,
        cancel: watch::Receiver<bool>,
    ) -> Result<TurnStartResult, HarnessError> {
        self.run_turn_internal(session_id, None, Vec::new(), None, cancel, None)
            .await
    }

    /// 使用调用方预分配的 run/turn 标识执行一轮对话（异步提交使用）。
    pub async fn run_turn_with_ids(
        &self,
        session_id: &str,
        prompt: String,
        cancel: watch::Receiver<bool>,
        identifiers: TurnIdentifiers,
    ) -> Result<TurnStartResult, HarnessError> {
        self.run_turn_internal(
            session_id,
            Some(prompt),
            Vec::new(),
            None,
            cancel,
            Some(identifiers),
        )
        .await
    }

    /// 使用调用方预分配标识执行带附件的异步 turn。
    pub async fn run_turn_with_ids_and_attachments(
        &self,
        session_id: &str,
        prompt: String,
        attachments: Vec<MessageAttachment>,
        cancel: watch::Receiver<bool>,
        identifiers: TurnIdentifiers,
    ) -> Result<TurnStartResult, HarnessError> {
        self.run_turn_internal(
            session_id,
            Some(prompt),
            attachments,
            None,
            cancel,
            Some(identifiers),
        )
        .await
    }

    async fn run_turn_internal(
        &self,
        session_id: &str,
        prompt: Option<String>,
        attachments: Vec<MessageAttachment>,
        cwd_override: Option<PathBuf>,
        cancel: watch::Receiver<bool>,
        identifiers: Option<TurnIdentifiers>,
    ) -> Result<TurnStartResult, HarnessError> {
        for attachment in &attachments {
            attachment
                .validate()
                .map_err(HarnessError::InvalidAttachment)?;
        }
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
        let effective_cwd = resolve_effective_cwd(&session.cwd, cwd_override)?;
        let mut pending_prompt = prompt;
        let mut pending_attachments = attachments;
        let mut pending_identifiers = identifiers;
        loop {
            let outcome = self
                .run_single_turn(SingleTurnRequest {
                    session: &session,
                    settings: &settings,
                    allowed_tools: allowed_tools.clone(),
                    cwd: &effective_cwd,
                    prompt: pending_prompt.take(),
                    attachments: std::mem::take(&mut pending_attachments),
                    identifiers: pending_identifiers.take(),
                    cancel: cancel.clone(),
                })
                .await;
            let Some(decision) = self.account_goal_turn(&session, &settings, &outcome).await else {
                return outcome.result;
            };
            if !self
                .goal_continuation
                .should_continue(&decision, &settings.goal)
                || *cancel.borrow()
            {
                return outcome.result;
            }
            let Some(goal) = decision.goal.as_ref() else {
                return outcome.result;
            };
            pending_prompt = Some(render_goal_continuation(goal));
        }
    }

    async fn run_single_turn(&self, request: SingleTurnRequest<'_>) -> SingleTurnOutcome {
        let SingleTurnRequest {
            session,
            settings,
            allowed_tools,
            cwd,
            prompt,
            attachments,
            identifiers,
            cancel,
        } = request;
        let session_id = session.id.as_str();
        let TurnIdentifiers { run_id, turn_id } = identifiers.unwrap_or_else(|| TurnIdentifiers {
            run_id: self.ids.new_id(),
            turn_id: self.ids.new_id(),
        });
        let config =
            match AgentRunConfig::from_settings(&run_id, session_id, &turn_id, &settings.agent) {
                Ok(config) => config,
                Err(error) => {
                    return SingleTurnOutcome {
                        result: Err(error.into()),
                        tokens_used: 0,
                        requests_used: 0,
                        active_time_ms: 0,
                        progress: false,
                    };
                }
            };
        let mut run = AgentRun::new(config);
        let meta = TurnMeta {
            session_id,
            run_id: &run_id,
            turn_id: &turn_id,
        };
        let span = self
            .telemetry
            .span(SpanSpec::new(TURN_SPAN).with_attribute(ATTR_SESSION_ID, session_id));
        let started = Instant::now();
        let limits = BudgetLimits::from_agent_settings(&settings.agent);
        self.budget.begin_run(&run_id, limits, self.clock.now_ms());
        let mut progress_tool_calls = 0_u32;
        let result = match self.start_turn(meta, prompt, attachments, cwd, &run).await {
            Ok(hook_context) => {
                let recovery = RecoveryState::new(settings.default_model.clone());
                let mut state = LoopState {
                    session,
                    meta,
                    pending_tool_calls: Vec::new(),
                    completed_tool_calls: Vec::new(),
                    hook_context,
                    cwd: cwd.to_path_buf(),
                    settings: Arc::clone(settings),
                    recovery,
                    allowed_tools,
                    instruction_dirs: std::collections::BTreeSet::new(),
                    transient_seq: 0,
                    active_skills: Vec::new(),
                    tool_activation: Arc::new(crate::harness::tools::InMemoryToolActivation::new()),
                    progress_tool_calls: 0,
                };
                let outcome = self.run_loop(&mut state, &mut run, cancel).await;
                progress_tool_calls = state.progress_tool_calls;
                outcome
            }
            Err(error) => Err(error),
        };
        self.telemetry.histogram_ms(
            TURN_LATENCY_METRIC,
            started.elapsed().as_secs_f64() * 1_000.0,
            &[],
        );
        let outcome = self.finish_turn(meta, &mut run, result, cwd, span).await;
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
}

/// 解析本次 turn 的实际工作目录：显式覆盖必须存在且为目录，否则 fail closed。
fn resolve_effective_cwd(
    session_cwd: &str,
    cwd_override: Option<PathBuf>,
) -> Result<PathBuf, HarnessError> {
    match cwd_override {
        Some(path) if path.is_dir() => Ok(path),
        Some(path) => Err(HarnessError::InvalidWorkingDirectory(
            path.display().to_string(),
        )),
        None => Ok(PathBuf::from(session_cwd)),
    }
}
