//! 子代理循环装配与事件发射：提示词渲染、审批代理、Started/Completed 事件。

use std::sync::Arc;

use oc_protocol::EventKind;
use serde_json::{Value, json};

use crate::constants::event_payload;
use crate::harness::approval::{ApprovalGateway, SessionApprovalProxy};
use crate::harness::driver::AgentLoop;
use crate::harness::hooks::{HookContext, HookScope};

use super::super::child::{
    ChildLoopParts, build_child_loop, child_settings_provider, effective_allowed_tools,
    render_prompt,
};
use super::super::types::{SubagentError, SubagentSnapshot};
use super::DefaultSubagentManager;
use super::support::PreparedSpawn;

impl DefaultSubagentManager {
    pub(super) fn build_loop_for(&self, prepared: &PreparedSpawn) -> Arc<dyn AgentLoop> {
        let current = self.settings.snapshot();
        let settings = child_settings_provider(
            Arc::clone(&self.settings),
            &prepared.profile,
            &prepared.model_policy,
        );
        let prompt = render_prompt(
            &prepared.profile,
            prepared.effective_cwd(),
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

    pub(super) async fn emit_started(
        &self,
        prepared: &PreparedSpawn,
        description: &str,
        background: bool,
    ) -> Result<(), SubagentError> {
        let worktree = prepared.worktree.as_ref();
        self.emit_event(
            &prepared.parent.id,
            EventKind::SubagentStarted,
            json!({
                event_payload::SUBAGENT_SESSION_ID: prepared.child.id,
                event_payload::SUBAGENT_TYPE: prepared.profile.name,
                event_payload::ISOLATION: prepared.isolation.as_str(),
                event_payload::WORKTREE: worktree.map(|record| record.name.as_str()),
                event_payload::WORKTREE_PATH: worktree.map(|record| record.path.as_str()),
                event_payload::WORKTREE_BRANCH: worktree.map(|record| record.branch.as_str()),
                event_payload::DESCRIPTION: description,
                event_payload::BACKGROUND: background,
                event_payload::MODEL: prepared.model_policy.model,
                event_payload::MODEL_SOURCE: prepared.model_policy.source.as_str(),
                event_payload::PARENT_MODEL: prepared.model_policy.parent_model,
            }),
        )
        .await
    }

    pub(super) async fn emit_completed(
        &self,
        snapshot: &SubagentSnapshot,
        background: bool,
    ) -> Result<(), SubagentError> {
        let mut payload = completed_payload(snapshot, background);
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
        self.emit_stop_hook(snapshot).await;
        Ok(())
    }

    async fn emit_stop_hook(&self, snapshot: &SubagentSnapshot) {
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
    }
}

fn completed_payload(snapshot: &SubagentSnapshot, background: bool) -> Value {
    let worktree = snapshot.worktree.as_ref();
    json!({
        event_payload::SUBAGENT_SESSION_ID: snapshot.session_id,
        event_payload::SUBAGENT_TYPE: snapshot.subagent_type,
        event_payload::WORKTREE: worktree.map(|record| record.name.as_str()),
        event_payload::WORKTREE_PATH: worktree.map(|record| record.path.as_str()),
        event_payload::WORKTREE_BRANCH: worktree.map(|record| record.branch.as_str()),
        event_payload::WORKTREE_RETAINED: worktree.map(|record| record.retained),
        event_payload::WORKTREE_DIRTY_FILES: worktree.map(|record| record.dirty_files),
        event_payload::WORKTREE_DIRTY_COMMITS: worktree.map(|record| record.dirty_commits),
        event_payload::DESCRIPTION: snapshot.description,
        event_payload::STATUS: snapshot.status.as_str(),
        event_payload::MODEL_CALLS: snapshot.model_calls,
        event_payload::BACKGROUND: background,
    })
}
