//! 默认子代理管理器：校验请求、创建子会话、装配子循环、后台登记与完成投递。

mod background;
mod context;
mod support;

use std::sync::{Arc, Mutex, PoisonError};

use oc_protocol::EventKind;
use serde_json::{Value, json};
use tokio::sync::{Semaphore, watch};

use crate::constants::event_payload;
use crate::harness::approval::{ApprovalGateway, SessionApprovalProxy};
use crate::harness::clock::{Clock, SystemClock};
use crate::harness::driver::AgentLoop;
use crate::harness::hooks::{HookContext, HookScope};
use crate::harness::settings::SettingsProvider;

use super::child::{
    ChildLoopParts, build_child_loop, child_settings_provider, effective_allowed_tools,
    render_prompt, run_child,
};
use super::model::SubagentModelResolver;
use super::ports::{SubagentFuture, SubagentManager};
use super::registry::SubagentRegistry;
use super::runtime::SubagentRuntime;
use super::state::{BackgroundState, wait_for_terminal};
use super::types::{
    SubagentError, SubagentLaunch, SubagentOutcome, SubagentProfile, SubagentProfileInfo,
    SubagentRequest, SubagentResumeRequest, SubagentSnapshot,
};
use context::fork_parent_messages;
use support::{PreparedSpawn, check_depth, completed_snapshot, validate_request};

const CHILD_TITLE_PREFIX: &str = "子代理：";

/// 默认子代理管理器：内存后台登记 + 复用 `ReActAgent` 子循环。
#[derive(Clone)]
pub struct DefaultSubagentManager {
    runtime: SubagentRuntime,
    settings: Arc<dyn SettingsProvider>,
    profiles: Arc<SubagentRegistry>,
    model_resolver: Arc<dyn SubagentModelResolver>,
    slots: Arc<Semaphore>,
    state: Arc<Mutex<BackgroundState>>,
}

impl DefaultSubagentManager {
    /// 以运行时端口、设置与类型注册表创建管理器。
    pub fn new(
        runtime: SubagentRuntime,
        settings: Arc<dyn SettingsProvider>,
        profiles: Arc<SubagentRegistry>,
        model_resolver: Arc<dyn SubagentModelResolver>,
    ) -> Self {
        let slots = Arc::new(Semaphore::new(
            settings.snapshot().subagent.max_concurrent.max(1),
        ));
        Self {
            runtime,
            settings,
            profiles,
            model_resolver,
            slots,
            state: Arc::new(Mutex::new(BackgroundState::default())),
        }
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, BackgroundState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn prepare_new(&self, request: &SubagentRequest) -> Result<PreparedSpawn, SubagentError> {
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
        let model_policy = self
            .model_resolver
            .resolve(request, &profile, &parent)
            .await?;
        let settings = self.settings.snapshot();
        let max_depth = settings.subagent.max_depth;
        let depth = check_depth(parent.delegation_depth, max_depth)?;
        let permit = self
            .slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| SubagentError::ConcurrencyLimit(settings.subagent.max_concurrent))?;
        let hook_context = self
            .subagent_start_hook(&parent, &profile, &request.description)
            .await?;
        let title = format!("{CHILD_TITLE_PREFIX}{}", request.description);
        let child = self
            .runtime
            .repositories
            .sessions
            .create_subagent_session(&parent.id, title)
            .await?;
        if request.fork_context {
            fork_parent_messages(&self.runtime, &parent.id, &child.id).await?;
        }
        let can_delegate = depth < max_depth;
        Ok(PreparedSpawn {
            parent,
            child,
            profile,
            can_delegate,
            permit,
            hook_context,
            model_policy,
        })
    }

    async fn prepare_resume(
        &self,
        request: &SubagentResumeRequest,
    ) -> Result<(PreparedSpawn, SubagentRequest), SubagentError> {
        let parent = self
            .runtime
            .repositories
            .sessions
            .get_session(&request.parent_session_id)
            .await?
            .ok_or_else(|| {
                SubagentError::ParentSessionNotFound(request.parent_session_id.clone())
            })?;
        let child = self
            .runtime
            .repositories
            .sessions
            .get_session(&request.session_id)
            .await?
            .ok_or_else(|| SubagentError::UnknownSubagent(request.session_id.clone()))?;
        if child.parent_session_id.as_deref() != Some(parent.id.as_str()) {
            return Err(SubagentError::UnknownSubagent(request.session_id.clone()));
        }
        if self.lock_state().is_running(&child.id) {
            return Err(SubagentError::NotResumable {
                session_id: child.id,
                reason: "子代理正在运行中".to_owned(),
            });
        }
        let profile_name = self
            .resolve_resume_profile_name(&parent.id, &child.id)
            .await?
            .ok_or_else(|| SubagentError::NotResumable {
                session_id: child.id.clone(),
                reason: "缺少 SubagentStarted 事件中的 subagent_type 元数据".to_owned(),
            })?;
        let profile = self.resolve_profile(&profile_name)?;
        let settings = self.settings.snapshot();
        let max_depth = settings.subagent.max_depth;
        if child.delegation_depth > max_depth {
            return Err(SubagentError::DepthExceeded {
                attempted: child.delegation_depth,
                max: max_depth,
            });
        }
        let can_delegate = child.delegation_depth < max_depth;
        let description = request
            .description
            .clone()
            .unwrap_or_else(|| "继续子代理会话".to_owned());
        let synthetic = SubagentRequest {
            parent_session_id: parent.id.clone(),
            description: description.clone(),
            prompt: request.prompt.clone(),
            subagent_type: profile.name.clone(),
            run_in_background: request.run_in_background,
            fork_context: false,
            model: request.model.clone(),
            parent_policy: request.parent_policy.clone(),
        };
        validate_request(&synthetic)?;
        let model_policy = self
            .model_resolver
            .resolve(&synthetic, &profile, &parent)
            .await?;
        let permit = self
            .slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| SubagentError::ConcurrencyLimit(settings.subagent.max_concurrent))?;
        let hook_context = self
            .subagent_start_hook(&parent, &profile, &description)
            .await?;
        Ok((
            PreparedSpawn {
                parent,
                child,
                profile,
                can_delegate,
                permit,
                hook_context,
                model_policy,
            },
            synthetic,
        ))
    }

    async fn resolve_resume_profile_name(
        &self,
        parent_session_id: &str,
        child_session_id: &str,
    ) -> Result<Option<String>, SubagentError> {
        const PAGE_LIMIT: u32 = 200;
        const MAX_PAGES: usize = 64;
        let mut after_seq = 0_u64;
        let mut found = None;
        for _ in 0..MAX_PAGES {
            let page = self
                .runtime
                .repositories
                .events
                .list_events(parent_session_id, after_seq, PAGE_LIMIT)
                .await?;
            if page.events.is_empty() {
                break;
            }
            for event in &page.events {
                if event.kind != EventKind::SubagentStarted {
                    continue;
                }
                let payload = &event.payload;
                let matches_child = payload
                    .get(crate::constants::event_payload::SUBAGENT_SESSION_ID)
                    .and_then(serde_json::Value::as_str)
                    == Some(child_session_id);
                if matches_child
                    && let Some(name) = payload
                        .get(crate::constants::event_payload::SUBAGENT_TYPE)
                        .and_then(serde_json::Value::as_str)
                {
                    found = Some(name.to_owned());
                }
            }
            if page.next_after_seq <= after_seq {
                break;
            }
            after_seq = page.next_after_seq;
        }
        Ok(found)
    }

    async fn subagent_start_hook(
        &self,
        parent: &oc_protocol::Session,
        profile: &SubagentProfile,
        description: &str,
    ) -> Result<String, SubagentError> {
        let provider = self.runtime.loop_factory.provider();
        let scope = HookScope::for_session(
            parent,
            provider.as_ref(),
            "",
            "",
            std::path::Path::new(&parent.cwd),
            profile.model.as_deref(),
        );
        let context = HookContext::subagent_start(
            scope,
            format!("pending:{description}"),
            Some(profile.name.clone()),
            profile.model.clone(),
            None,
        );
        let outcome = self
            .runtime
            .loop_factory
            .hooks()
            .evaluate_async(&context)
            .await;
        if let Some(reason) = outcome.block_reason() {
            return Err(SubagentError::InvalidRequest(format!(
                "SubagentStart Hook 阻断子代理：{reason}"
            )));
        }
        Ok(outcome.context_text().unwrap_or_default())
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
        let settings = child_settings_provider(
            Arc::clone(&self.settings),
            &prepared.profile,
            &prepared.model_policy,
        );
        let prompt = render_prompt(
            &prepared.profile,
            &prepared.child.cwd,
            &current.identity_prompt,
            prepared.can_delegate,
        );
        let prompt = if prepared.hook_context.trim().is_empty() {
            prompt
        } else {
            format!("{prompt}\n\n{}", prepared.hook_context)
        };
        let allowed = effective_allowed_tools(
            &prepared.profile,
            prepared.can_delegate,
            &self.runtime.tools.names(),
        );
        let approvals = self.child_approvals(prepared);
        build_child_loop(ChildLoopParts {
            runtime: &self.runtime,
            profile: &prepared.profile,
            prompt,
            allowed_tools: allowed,
            settings,
            approvals,
        })
    }

    fn child_approvals(&self, prepared: &PreparedSpawn) -> Arc<dyn ApprovalGateway> {
        Arc::new(SessionApprovalProxy::new(
            Arc::clone(&self.runtime.approvals),
            self.runtime.repositories.clone(),
            prepared.parent.id.clone(),
            prepared.child.id.clone(),
            format!("子代理：{}", prepared.profile.name),
        ))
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
                event_payload::MODEL: prepared.model_policy.model,
                event_payload::MODEL_SOURCE: prepared.model_policy.source.as_str(),
                event_payload::PARENT_MODEL: prepared.model_policy.parent_model,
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
        .await?;
        let parent = self
            .runtime
            .repositories
            .sessions
            .get_session(&snapshot.parent_session_id)
            .await
            .ok()
            .flatten();
        let scope = match parent {
            Some(parent) => HookScope::for_session(
                &parent,
                self.runtime.loop_factory.provider().as_ref(),
                "",
                "",
                std::path::Path::new(&parent.cwd),
                snapshot.model.as_deref(),
            ),
            None => HookScope::new(&snapshot.parent_session_id, "", "", ""),
        };
        let hook = HookContext::subagent_stop(
            scope,
            snapshot.session_id.clone(),
            Some(snapshot.subagent_type.clone()),
            snapshot.status.as_str(),
        );
        let _ = self
            .runtime
            .loop_factory
            .hooks()
            .evaluate_async(&hook)
            .await;
        Ok(())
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
            prepared.model_policy.clone(),
        )
        .await;
        let model_error = outcome
            .model_failure_code
            .as_ref()
            .map(|code| model_unavailable(prepared, code));
        let mut snapshot = completed_snapshot(
            prepared,
            &request.description,
            &outcome,
            started_at_ms,
            SystemClock.now_ms(),
        );
        if let Some(error) = &model_error {
            snapshot.error = Some(error.to_string());
        }
        self.emit_completed(&snapshot, false).await?;
        if outcome.cancelled {
            return Err(SubagentError::Cancelled {
                session_id: snapshot.session_id,
            });
        }
        if let Some(error) = model_error {
            return Err(error);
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
}

fn model_unavailable(prepared: &PreparedSpawn, code: &str) -> SubagentError {
    SubagentError::ModelUnavailable {
        session_id: prepared.child.id.clone(),
        model: prepared.model_policy.model.clone(),
        model_source: prepared.model_policy.source.as_str().to_owned(),
        failure_code: code.to_owned(),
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
            let prepared = self.prepare_new(&request).await?;
            self.emit_started(&prepared, &request.description, false)
                .await?;
            let result = self.run_foreground(&prepared, &request, cancel).await;
            drop(prepared.permit);
            result.map(SubagentLaunch::Completed)
        })
    }

    fn resume(
        &self,
        request: SubagentResumeRequest,
        cancel: watch::Receiver<bool>,
    ) -> SubagentFuture<'_, Result<SubagentLaunch, SubagentError>> {
        Box::pin(async move {
            let (prepared, synthetic) = self.prepare_resume(&request).await?;
            if synthetic.run_in_background {
                let snapshot = self.start_background_prepared(prepared, synthetic).await?;
                return Ok(SubagentLaunch::Started(snapshot));
            }
            self.emit_started(&prepared, &synthetic.description, false)
                .await?;
            let result = self.run_foreground(&prepared, &synthetic, cancel).await;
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
