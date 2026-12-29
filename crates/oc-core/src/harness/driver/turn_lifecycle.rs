//! Turn 生命周期：启动、执行、完成、取消与失败收尾。

use std::path::{Path, PathBuf};
use std::time::Instant;

use oc_agent::{AgentRun, AgentRunConfig};
use oc_protocol::{EventKind, MessageAttachment, MessageRole, TurnResultStatus, TurnStartResult};
use serde_json::json;
use tokio::sync::watch;

use crate::constants::event_payload;
use crate::domain::error::StoreError;
use crate::domain::models::MessageDraft;
use crate::domain::repositories::with_unit_of_work;
use crate::harness::budget::BudgetLimits;
use crate::harness::error::HarnessError;
use crate::harness::hooks::{HookContext, HookDecision, HookEvent, HookScope, StopOutcome};
use crate::harness::recovery::RecoveryState;
use crate::harness::telemetry::ATTR_SESSION_ID;
use crate::harness::telemetry::{SpanHandle, SpanSpec, SpanStatus};

use super::loop_runner::LoopState;
use super::state_machine::StateMachineAgentLoop;
use super::support::phase_name;
use super::types::{TurnIdentifiers, TurnMeta};

const CANCEL_SIGNAL: &str = "cancelled";
const TURN_SPAN: &str = "turn";
const TURN_LATENCY_METRIC: &str = "turn.latency_ms";
const TURN_STARTED_METRIC: &str = "turn.started";
const TURN_CANCELLED_METRIC: &str = "turn.cancelled";
const TURN_FAILED_METRIC: &str = "turn.failed";
const TURN_BLOCKED_METRIC: &str = "turn.blocked";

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
        let TurnIdentifiers { run_id, turn_id } = identifiers.unwrap_or_else(|| TurnIdentifiers {
            run_id: self.ids.new_id(),
            turn_id: self.ids.new_id(),
        });
        let config = AgentRunConfig::from_settings(&run_id, session_id, &turn_id, &settings.agent)?;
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
        let result = match self
            .start_turn(meta, prompt, attachments, &effective_cwd, &run)
            .await
        {
            Ok(hook_context) => {
                let recovery = RecoveryState::new(settings.default_model.clone());
                let mut state = LoopState {
                    session: &session,
                    meta,
                    pending_tool_calls: Vec::new(),
                    completed_tool_calls: Vec::new(),
                    base_system_prompt: settings
                        .render_system_prompt(&effective_cwd.to_string_lossy()),
                    hook_context,
                    cwd: effective_cwd.clone(),
                    settings,
                    recovery,
                    allowed_tools,
                    transient_seq: 0,
                    active_skills: Vec::new(),
                };
                self.run_loop(&mut state, &mut run, cancel).await
            }
            Err(error) => Err(error),
        };
        self.telemetry.histogram_ms(
            TURN_LATENCY_METRIC,
            started.elapsed().as_secs_f64() * 1_000.0,
            &[],
        );
        let outcome = self
            .finish_turn(meta, &mut run, result, &effective_cwd, span)
            .await;
        self.budget.clear(&run_id);
        outcome
    }

    async fn start_turn(
        &self,
        meta: TurnMeta<'_>,
        prompt: Option<String>,
        attachments: Vec<MessageAttachment>,
        cwd: &Path,
        run: &AgentRun,
    ) -> Result<Vec<String>, HarnessError> {
        let mut hook_context = Vec::new();
        let scope = HookScope::with_cwd(meta.session_id, meta.run_id, meta.turn_id, cwd);
        if self
            .messages
            .list_messages(meta.session_id)
            .await?
            .is_empty()
        {
            match self
                .hooks
                .evaluate_async(&HookContext::session_start(scope.clone(), "start"))
                .await
            {
                HookDecision::Block { reason } => {
                    return Err(HarnessError::HookBlocked {
                        event: HookEvent::SessionStart.as_str(),
                        reason,
                    });
                }
                HookDecision::Inject { context } => hook_context.push(context),
                HookDecision::Continue => {}
            }
        }
        let user_message = match prompt {
            Some(prompt) => {
                self.submit_user_prompt(meta, prompt, attachments, cwd, &mut hook_context)
                    .await?
            }
            None => None,
        };
        let payload = json!({
            event_payload::RUN_ID: meta.run_id,
            event_payload::TURN_ID: meta.turn_id,
        });
        let snapshot = crate::domain::models::RunSnapshot::new(
            meta.run_id,
            meta.session_id,
            meta.turn_id,
            phase_name(run.phase()),
            self.clock.now_ms(),
        )
        .with_model_calls(run.model_calls(), Vec::new());
        self.persist_turn_start(meta.session_id, user_message, payload, snapshot)
            .await?;
        self.telemetry.counter(TURN_STARTED_METRIC, 1, &[]);
        Ok(hook_context)
    }

    async fn submit_user_prompt(
        &self,
        meta: TurnMeta<'_>,
        prompt: String,
        attachments: Vec<MessageAttachment>,
        cwd: &Path,
        hook_context: &mut Vec<String>,
    ) -> Result<Option<MessageDraft>, HarnessError> {
        let scope = HookScope::with_cwd(meta.session_id, meta.run_id, meta.turn_id, cwd);
        let context = HookContext::user_prompt(scope, prompt.clone());
        match self.hooks.evaluate_async(&context).await {
            HookDecision::Block { reason } => Err(HarnessError::HookBlocked {
                event: HookEvent::UserPromptSubmit.as_str(),
                reason,
            }),
            HookDecision::Inject { context } => {
                hook_context.push(context);
                Ok(Some(user_draft(meta, prompt, attachments)))
            }
            HookDecision::Continue => Ok(Some(user_draft(meta, prompt, attachments))),
        }
    }

    async fn persist_turn_start(
        &self,
        session_id: &str,
        user_message: Option<MessageDraft>,
        payload: serde_json::Value,
        snapshot: crate::domain::models::RunSnapshot,
    ) -> Result<(), HarnessError> {
        with_unit_of_work(
            &*self.unit_of_work,
            async |repos| -> Result<(), HarnessError> {
                if let Some(draft) = user_message {
                    repos.messages.append_message(draft).await?;
                }
                repos
                    .events
                    .append_event(session_id, EventKind::TurnStarted, payload)
                    .await?;
                repos.run_snapshots.save(snapshot).await?;
                Ok(())
            },
        )
        .await
    }

    async fn finish_turn(
        &self,
        meta: TurnMeta<'_>,
        run: &mut AgentRun,
        result: Result<TurnStartResult, HarnessError>,
        cwd: &Path,
        span: Box<dyn SpanHandle>,
    ) -> Result<TurnStartResult, HarnessError> {
        match result {
            Ok(outcome) => {
                span.finish(SpanStatus::Ok);
                Ok(outcome)
            }
            Err(HarnessError::Cancelled) => self.finish_cancelled(meta, run, cwd, span).await,
            Err(error @ HarnessError::HookBlocked { .. }) => {
                let failure_code = error.failure_code();
                self.telemetry.counter(TURN_BLOCKED_METRIC, 1, &[]);
                span.finish(SpanStatus::Error(failure_code.to_owned()));
                Err(error)
            }
            Err(error) => self.finish_failed(meta, run, error, cwd, span).await,
        }
    }

    async fn finish_cancelled(
        &self,
        meta: TurnMeta<'_>,
        run: &mut AgentRun,
        cwd: &Path,
        span: Box<dyn SpanHandle>,
    ) -> Result<TurnStartResult, HarnessError> {
        let _ = run.cancel();
        let payload = json!({
            event_payload::RUN_ID: meta.run_id,
            event_payload::TURN_ID: meta.turn_id,
            event_payload::MODEL_CALLS: run.model_calls(),
        });
        let snapshot = self
            .build_snapshot(meta, run, Vec::new())
            .finish(Some(CANCEL_SIGNAL.to_owned()), self.clock.now_ms());
        let session_id = meta.session_id;
        with_unit_of_work(
            &*self.unit_of_work,
            async |repos| -> Result<(), HarnessError> {
                repos
                    .events
                    .append_event(session_id, EventKind::TurnCancelled, payload)
                    .await?;
                repos.run_snapshots.save(snapshot).await?;
                Ok(())
            },
        )
        .await?;
        self.telemetry.counter(TURN_CANCELLED_METRIC, 1, &[]);
        self.observe_stop_hooks(meta, cwd, StopOutcome::Cancelled, None)
            .await;
        span.finish(SpanStatus::Error(CANCEL_SIGNAL.to_owned()));
        Ok(TurnStartResult {
            run_id: meta.run_id.to_owned(),
            turn_id: meta.turn_id.to_owned(),
            status: TurnResultStatus::Cancelled,
            final_response: String::new(),
            model_calls: run.model_calls(),
        })
    }

    async fn finish_failed(
        &self,
        meta: TurnMeta<'_>,
        run: &mut AgentRun,
        error: HarnessError,
        cwd: &Path,
        span: Box<dyn SpanHandle>,
    ) -> Result<TurnStartResult, HarnessError> {
        let failure_code = error.failure_code();
        let payload = json!({
            event_payload::RUN_ID: meta.run_id,
            event_payload::TURN_ID: meta.turn_id,
            event_payload::REASON: failure_code,
            event_payload::MODEL_CALLS: run.model_calls(),
        });
        let snapshot = self
            .build_snapshot(meta, run, Vec::new())
            .finish(Some(failure_code.to_owned()), self.clock.now_ms());
        let session_id = meta.session_id;
        let recorded = with_unit_of_work(
            &*self.unit_of_work,
            async |repos| -> Result<(), HarnessError> {
                repos
                    .events
                    .append_event(session_id, EventKind::TurnFailed, payload)
                    .await?;
                repos.run_snapshots.save(snapshot).await?;
                Ok(())
            },
        )
        .await;
        if let Err(record_error) = recorded {
            tracing::warn!(error = %record_error, "记录失败 turn 事件与快照失败");
        }
        self.telemetry
            .counter(TURN_FAILED_METRIC, 1, &[("reason", failure_code)]);
        self.observe_stop_hooks(meta, cwd, StopOutcome::Failed, None)
            .await;
        span.finish(SpanStatus::Error(failure_code.to_owned()));
        Err(error)
    }
}

fn user_draft(
    meta: TurnMeta<'_>,
    prompt: String,
    attachments: Vec<MessageAttachment>,
) -> MessageDraft {
    MessageDraft::text(meta.session_id, MessageRole::User, prompt).with_attachments(attachments)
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
