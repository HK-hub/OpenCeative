//! 子代理创建/续聊准备：校验、类型与模型解析、Hook、worktree 隔离与子会话创建。

use oc_protocol::{EventKind, Session};
use serde_json::Value;
use tokio::sync::OwnedSemaphorePermit;

use crate::constants::event_payload;
use crate::harness::hooks::{HookContext, HookScope};

use super::super::types::{
    SubagentError, SubagentIsolation, SubagentProfile, SubagentRequest, SubagentResumeRequest,
};
use super::DefaultSubagentManager;
use super::context::fork_parent_messages;
use super::support::{PreparedSpawn, check_depth, validate_request};

const CHILD_TITLE_PREFIX: &str = "子代理：";
const PAGE_LIMIT: u32 = 200;
const MAX_PAGES: usize = 64;

struct ResumeMetadata {
    profile_name: String,
    isolation: SubagentIsolation,
    worktree: Option<String>,
}

impl DefaultSubagentManager {
    pub(super) async fn prepare_new(
        &self,
        request: &SubagentRequest,
    ) -> Result<PreparedSpawn, SubagentError> {
        validate_request(request)?;
        let profile = self.resolve_profile(&request.subagent_type)?;
        let parent = self.parent_session(&request.parent_session_id).await?;
        let model_policy = self
            .model_resolver
            .resolve(request, &profile, &parent)
            .await?;
        let settings = self.settings.snapshot();
        let max_depth = settings.subagent.max_depth;
        let depth = check_depth(parent.delegation_depth, max_depth)?;
        let permit = self.acquire_permit(settings.subagent.max_concurrent)?;
        let hook_context = self
            .subagent_start_hook(&parent, &profile, &request.description)
            .await?;
        let worktree = self.create_isolation(&parent, request.isolation).await?;
        let child = match self.create_child(&parent, request).await {
            Ok(child) => child,
            Err(error) => {
                self.rollback_isolation(&parent, worktree.as_ref()).await;
                return Err(error);
            }
        };
        Ok(PreparedSpawn {
            parent,
            child,
            profile,
            can_delegate: depth < max_depth,
            permit,
            hook_context,
            model_policy,
            isolation: request.isolation,
            worktree,
        })
    }

    pub(super) async fn prepare_resume(
        &self,
        request: &SubagentResumeRequest,
    ) -> Result<(PreparedSpawn, SubagentRequest), SubagentError> {
        let (parent, child) = self.load_resume_pair(request).await?;
        let metadata = self.resume_metadata(&parent.id, &child.id).await?;
        let profile = self.resolve_profile(&metadata.profile_name)?;
        let settings = self.settings.snapshot();
        let max_depth = settings.subagent.max_depth;
        if child.delegation_depth > max_depth {
            return Err(SubagentError::DepthExceeded {
                attempted: child.delegation_depth,
                max: max_depth,
            });
        }
        let description = request
            .description
            .clone()
            .unwrap_or_else(|| "继续子代理会话".to_owned());
        let synthetic = resume_request(request, &parent, &profile, description, metadata.isolation);
        validate_request(&synthetic)?;
        let model_policy = self
            .model_resolver
            .resolve(&synthetic, &profile, &parent)
            .await?;
        let permit = self.acquire_permit(settings.subagent.max_concurrent)?;
        let hook_context = self
            .subagent_start_hook(&parent, &profile, &synthetic.description)
            .await?;
        let worktree = self
            .resume_isolation(&parent, metadata.isolation, metadata.worktree.as_deref())
            .await?;
        let can_delegate = child.delegation_depth < max_depth;
        let prepared = PreparedSpawn {
            parent,
            child,
            profile,
            can_delegate,
            permit,
            hook_context,
            model_policy,
            isolation: metadata.isolation,
            worktree,
        };
        Ok((prepared, synthetic))
    }

    async fn parent_session(&self, session_id: &str) -> Result<Session, SubagentError> {
        self.runtime
            .repositories
            .sessions
            .get_session(session_id)
            .await?
            .ok_or_else(|| SubagentError::ParentSessionNotFound(session_id.to_owned()))
    }

    async fn load_resume_pair(
        &self,
        request: &SubagentResumeRequest,
    ) -> Result<(Session, Session), SubagentError> {
        let parent = self.parent_session(&request.parent_session_id).await?;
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
        Ok((parent, child))
    }

    async fn create_child(
        &self,
        parent: &Session,
        request: &SubagentRequest,
    ) -> Result<Session, SubagentError> {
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
        Ok(child)
    }

    fn acquire_permit(&self, max_concurrent: usize) -> Result<OwnedSemaphorePermit, SubagentError> {
        self.slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| SubagentError::ConcurrencyLimit(max_concurrent))
    }

    async fn resume_metadata(
        &self,
        parent_session_id: &str,
        child_session_id: &str,
    ) -> Result<ResumeMetadata, SubagentError> {
        self.resolve_resume_metadata(parent_session_id, child_session_id)
            .await?
            .ok_or_else(|| SubagentError::NotResumable {
                session_id: child_session_id.to_owned(),
                reason: "缺少 SubagentStarted 事件中的 subagent_type/isolation 元数据".to_owned(),
            })
    }

    async fn resolve_resume_metadata(
        &self,
        parent_session_id: &str,
        child_session_id: &str,
    ) -> Result<Option<ResumeMetadata>, SubagentError> {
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
                if event.kind == EventKind::SubagentStarted
                    && let Some(metadata) =
                        resume_metadata_from_payload(&event.payload, child_session_id)
                {
                    found = Some(metadata);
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
        parent: &Session,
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
}

fn resume_metadata_from_payload(payload: &Value, child_session_id: &str) -> Option<ResumeMetadata> {
    let matches_child = payload
        .get(event_payload::SUBAGENT_SESSION_ID)
        .and_then(Value::as_str)
        == Some(child_session_id);
    if !matches_child {
        return None;
    }
    let profile_name = payload
        .get(event_payload::SUBAGENT_TYPE)
        .and_then(Value::as_str)?
        .to_owned();
    let isolation = SubagentIsolation::parse(
        payload
            .get(event_payload::ISOLATION)
            .and_then(Value::as_str)?,
    )?;
    let worktree = payload
        .get(event_payload::WORKTREE)
        .and_then(Value::as_str)
        .map(str::to_owned);
    Some(ResumeMetadata {
        profile_name,
        isolation,
        worktree,
    })
}

fn resume_request(
    request: &SubagentResumeRequest,
    parent: &Session,
    profile: &SubagentProfile,
    description: String,
    isolation: SubagentIsolation,
) -> SubagentRequest {
    SubagentRequest {
        parent_session_id: parent.id.clone(),
        description,
        prompt: request.prompt.clone(),
        subagent_type: profile.name.clone(),
        run_in_background: request.run_in_background,
        fork_context: false,
        isolation,
        model: request.model.clone(),
        parent_policy: request.parent_policy.clone(),
    }
}
