//! 默认子代理管理器：校验请求、创建子会话、装配子循环、后台登记与完成投递。

use std::sync::{Arc, Mutex, PoisonError};

use oc_protocol::{EventKind, Session};
use serde_json::{Value, json};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};

use crate::constants::event_payload;
use crate::harness::clock::{Clock, SystemClock};
use crate::harness::driver::AgentLoop;
use crate::harness::settings::SettingsProvider;

use super::child::{
    ChildRunOutcome, build_child_loop, child_settings_provider, effective_allowed_tools,
    render_prompt, run_child,
};
use super::notification;
use super::ports::{SubagentFuture, SubagentManager};
use super::registry::SubagentRegistry;
use super::runtime::SubagentRuntime;
use super::state::{BackgroundEntry, BackgroundState, wait_for_terminal};
use super::types::{
    MAX_SUBAGENT_DESCRIPTION_CHARS, SubagentError, SubagentLaunch, SubagentOutcome,
    SubagentProfile, SubagentProfileInfo, SubagentRequest, SubagentSnapshot, SubagentStatus,
};

const CHILD_TITLE_PREFIX: &str = "子代理：";
const EMPTY_DESCRIPTION: &str = "description 不能为空";
const EMPTY_PROMPT: &str = "prompt 不能为空";
const EMPTY_TYPE: &str = "subagent_type 不能为空";

/// 默认子代理管理器：内存后台登记 + 复用 `ReActAgent` 子循环。
#[derive(Clone)]
pub struct DefaultSubagentManager {
    runtime: SubagentRuntime,
    settings: Arc<dyn SettingsProvider>,
    profiles: Arc<SubagentRegistry>,
    slots: Arc<Semaphore>,
    state: Arc<Mutex<BackgroundState>>,
}

struct PreparedSpawn {
    parent: Session,
    child: Session,
    profile: SubagentProfile,
    can_delegate: bool,
    permit: OwnedSemaphorePermit,
}

impl DefaultSubagentManager {
    /// 以运行时端口、设置与类型注册表创建管理器。
    pub fn new(
        runtime: SubagentRuntime,
        settings: Arc<dyn SettingsProvider>,
        profiles: Arc<SubagentRegistry>,
    ) -> Self {
        let slots = Arc::new(Semaphore::new(
            settings.snapshot().subagent.max_concurrent.max(1),
        ));
        Self {
            runtime,
            settings,
            profiles,
            slots,
            state: Arc::new(Mutex::new(BackgroundState::default())),
        }
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, BackgroundState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn prepare(&self, request: &SubagentRequest) -> Result<PreparedSpawn, SubagentError> {
        validate_request(request)?;
        let profile = self.resolve_profile(&request.subagent_type)?;
        let parent = self
            .runtime
            .repositories
            .sessions
            .get_session(&request.parent_session_id)
            .await?
            .ok_or_else(|| {
                SubagentError::ParentSessionNotFound(request.parent_session_id.clone())
            })?;
        let settings = self.settings.snapshot();
        let max_depth = settings.subagent.max_depth;
        let depth = check_depth(parent.delegation_depth, max_depth)?;
        let permit = self
            .slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| SubagentError::ConcurrencyLimit(settings.subagent.max_concurrent))?;
        let title = format!("{CHILD_TITLE_PREFIX}{}", request.description);
        let child = self
            .runtime
            .repositories
            .sessions
            .create_subagent_session(&parent.id, title)
            .await?;
        let can_delegate = depth < max_depth;
        Ok(PreparedSpawn {
            parent,
            child,
            profile,
            can_delegate,
            permit,
        })
    }

    fn resolve_profile(&self, name: &str) -> Result<SubagentProfile, SubagentError> {
        self.profiles.get(name).cloned().ok_or_else(|| {
            SubagentError::UnknownProfile(format!(
                "{name}（可用类型：{}）",
                self.profiles.names().join(", ")
            ))
        })
    }

    fn build_loop_for(&self, prepared: &PreparedSpawn) -> Arc<dyn AgentLoop> {
        let current = self.settings.snapshot();
        let settings = child_settings_provider(Arc::clone(&self.settings));
        let prompt = render_prompt(
            &prepared.profile,
            &prepared.child.cwd,
            &current.identity_prompt,
            prepared.can_delegate,
        );
        let allowed = effective_allowed_tools(
            &prepared.profile,
            prepared.can_delegate,
            &self.runtime.tools.names(),
        );
        build_child_loop(&self.runtime, &prepared.profile, prompt, allowed, settings)
    }

    async fn emit_event(
        &self,
        session_id: &str,
        kind: EventKind,
        payload: Value,
    ) -> Result<(), SubagentError> {
        self.runtime
            .repositories
            .events
            .append_event(session_id, kind, payload)
            .await?;
        Ok(())
    }

    async fn emit_started(
        &self,
        prepared: &PreparedSpawn,
        description: &str,
        background: bool,
    ) -> Result<(), SubagentError> {
        self.emit_event(
            &prepared.parent.id,
            EventKind::SubagentStarted,
            json!({
                event_payload::SUBAGENT_SESSION_ID: prepared.child.id,
                event_payload::SUBAGENT_TYPE: prepared.profile.name,
                event_payload::DESCRIPTION: description,
                event_payload::BACKGROUND: background,
            }),
        )
        .await
    }

    async fn emit_completed(
        &self,
        snapshot: &SubagentSnapshot,
        background: bool,
    ) -> Result<(), SubagentError> {
        let mut payload = json!({
            event_payload::SUBAGENT_SESSION_ID: snapshot.session_id,
            event_payload::SUBAGENT_TYPE: snapshot.subagent_type,
            event_payload::DESCRIPTION: snapshot.description,
            event_payload::STATUS: snapshot.status.as_str(),
            event_payload::MODEL_CALLS: snapshot.model_calls,
            event_payload::BACKGROUND: background,
        });
        if let Some(error) = &snapshot.error
            && let Some(object) = payload.as_object_mut()
        {
            object.insert(
                event_payload::REASON.to_owned(),
                Value::String(error.clone()),
            );
        }
        self.emit_event(
            &snapshot.parent_session_id,
            EventKind::SubagentCompleted,
            payload,
        )
        .await
    }

    async fn run_foreground(
        &self,
        prepared: &PreparedSpawn,
        request: &SubagentRequest,
        cancel: watch::Receiver<bool>,
    ) -> Result<SubagentOutcome, SubagentError> {
        let started_at_ms = SystemClock.now_ms();
        let loop_impl = self.build_loop_for(prepared);
        let outcome = run_child(
            &loop_impl,
            &prepared.child.id,
            request.prompt.clone(),
            cancel,
        )
        .await;
        let snapshot = completed_snapshot(
            prepared,
            &request.description,
            &outcome,
            started_at_ms,
            SystemClock.now_ms(),
        );
        self.emit_completed(&snapshot, false).await?;
        if outcome.cancelled {
            return Err(SubagentError::Cancelled {
                session_id: snapshot.session_id,
            });
        }
        if let Some(reason) = outcome.error {
            return Err(SubagentError::Failed {
                session_id: snapshot.session_id,
                reason,
            });
        }
        Ok(SubagentOutcome {
            parent_session_id: snapshot.parent_session_id,
            session_id: snapshot.session_id,
            run_id: outcome.run_id,
            turn_id: outcome.turn_id,
            subagent_type: snapshot.subagent_type,
            final_response: snapshot.final_response.unwrap_or_default(),
            model_calls: outcome.model_calls,
        })
    }

    async fn start_background(
        &self,
        request: SubagentRequest,
    ) -> Result<SubagentSnapshot, SubagentError> {
        let prepared = self.prepare(&request).await?;
        self.emit_started(&prepared, &request.description, true)
            .await?;
        let (cancel_tx, cancel_rx) = watch::channel(false);
        let initial = SubagentSnapshot {
            parent_session_id: prepared.parent.id.clone(),
            session_id: prepared.child.id.clone(),
            subagent_type: prepared.profile.name.clone(),
            description: request.description.clone(),
            status: SubagentStatus::Running,
            started_at_ms: SystemClock.now_ms(),
            finished_at_ms: None,
            model_calls: 0,
            final_response: None,
            error: None,
        };
        self.lock_state().insert(
            initial.session_id.clone(),
            BackgroundEntry {
                snapshot: initial.clone(),
                cancel_tx,
                kill_requested: false,
            },
        );
        let worker = self.clone();
        tokio::spawn(async move {
            worker
                .run_background_worker(prepared, request, cancel_rx)
                .await;
        });
        Ok(initial)
    }

    async fn run_background_worker(
        self,
        prepared: PreparedSpawn,
        request: SubagentRequest,
        cancel: watch::Receiver<bool>,
    ) {
        let loop_impl = self.build_loop_for(&prepared);
        let outcome = run_child(&loop_impl, &prepared.child.id, request.prompt, cancel).await;
        drop(prepared.permit);
        let status = status_of(&outcome);
        let snapshot = {
            let mut state = self.lock_state();
            state.update_terminal(
                &prepared.child.id,
                status,
                outcome.model_calls,
                outcome.final_response,
                outcome.error,
                SystemClock.now_ms(),
            )
        };
        let Some(snapshot) = snapshot else {
            return;
        };
        if let Err(error) = self.emit_completed(&snapshot, true).await {
            tracing::warn!(error = %error, "后台子代理完成事件写入失败");
        }
        notification::deliver(&self.runtime, &self.settings, &snapshot).await;
    }
}

impl SubagentManager for DefaultSubagentManager {
    fn profiles(&self) -> Vec<SubagentProfileInfo> {
        self.profiles.infos()
    }

    fn spawn(
        &self,
        request: SubagentRequest,
        cancel: watch::Receiver<bool>,
    ) -> SubagentFuture<'_, Result<SubagentLaunch, SubagentError>> {
        Box::pin(async move {
            if request.run_in_background {
                let snapshot = self.start_background(request).await?;
                return Ok(SubagentLaunch::Started(snapshot));
            }
            let prepared = self.prepare(&request).await?;
            self.emit_started(&prepared, &request.description, false)
                .await?;
            let result = self.run_foreground(&prepared, &request, cancel).await;
            drop(prepared.permit);
            result.map(SubagentLaunch::Completed)
        })
    }

    fn list(&self, parent_session_id: &str) -> Vec<SubagentSnapshot> {
        self.lock_state().snapshots_of(parent_session_id)
    }

    fn wait(
        &self,
        parent_session_id: &str,
        session_ids: &[String],
        wait_ms: u64,
    ) -> SubagentFuture<'_, Result<Vec<SubagentSnapshot>, SubagentError>> {
        let state = Arc::clone(&self.state);
        let parent = parent_session_id.to_owned();
        let ids = session_ids.to_vec();
        Box::pin(async move { wait_for_terminal(&state, &parent, &ids, wait_ms).await })
    }

    fn kill(&self, parent_session_id: &str, session_id: &str) -> bool {
        self.lock_state()
            .request_kill(parent_session_id, session_id)
    }
}

fn validate_request(request: &SubagentRequest) -> Result<(), SubagentError> {
    if request.description.trim().is_empty() {
        return Err(SubagentError::InvalidRequest(EMPTY_DESCRIPTION.to_owned()));
    }
    if request.description.chars().count() > MAX_SUBAGENT_DESCRIPTION_CHARS {
        return Err(SubagentError::InvalidRequest(format!(
            "description 不能超过 {MAX_SUBAGENT_DESCRIPTION_CHARS} 个字符"
        )));
    }
    if request.prompt.trim().is_empty() {
        return Err(SubagentError::InvalidRequest(EMPTY_PROMPT.to_owned()));
    }
    if request.subagent_type.trim().is_empty() {
        return Err(SubagentError::InvalidRequest(EMPTY_TYPE.to_owned()));
    }
    Ok(())
}

fn check_depth(parent_depth: u32, max_depth: u32) -> Result<u32, SubagentError> {
    let depth = parent_depth
        .checked_add(1)
        .ok_or(SubagentError::DepthExceeded {
            attempted: u32::MAX,
            max: max_depth,
        })?;
    if depth > max_depth {
        return Err(SubagentError::DepthExceeded {
            attempted: depth,
            max: max_depth,
        });
    }
    Ok(depth)
}

fn status_of(outcome: &ChildRunOutcome) -> SubagentStatus {
    if outcome.cancelled {
        SubagentStatus::Cancelled
    } else if outcome.error.is_some() {
        SubagentStatus::Failed
    } else {
        SubagentStatus::Succeeded
    }
}

fn completed_snapshot(
    prepared: &PreparedSpawn,
    description: &str,
    outcome: &ChildRunOutcome,
    started_at_ms: u64,
    finished_at_ms: u64,
) -> SubagentSnapshot {
    SubagentSnapshot {
        parent_session_id: prepared.parent.id.clone(),
        session_id: prepared.child.id.clone(),
        subagent_type: prepared.profile.name.clone(),
        description: description.to_owned(),
        status: status_of(outcome),
        started_at_ms,
        finished_at_ms: Some(finished_at_ms),
        model_calls: outcome.model_calls,
        final_response: outcome.final_response.clone(),
        error: outcome.error.clone(),
    }
}
