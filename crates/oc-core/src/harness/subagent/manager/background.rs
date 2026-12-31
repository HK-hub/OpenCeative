//! 后台子代理启动与工作线程：登记、运行、终态更新、事件与完成回灌。

use tokio::sync::watch;

use crate::harness::clock::{Clock, SystemClock};

use super::super::child::run_child;
use super::super::notification;
use super::super::state::{BackgroundEntry, TerminalUpdate};
use super::super::types::{SubagentError, SubagentRequest, SubagentSnapshot, SubagentStatus};
use super::DefaultSubagentManager;
use super::support::{PreparedSpawn, model_unavailable, status_of};

impl DefaultSubagentManager {
    pub(super) async fn start_background(
        &self,
        request: SubagentRequest,
    ) -> Result<SubagentSnapshot, SubagentError> {
        let prepared = self.prepare_new(&request).await?;
        self.start_background_prepared(prepared, request).await
    }

    pub(super) async fn start_background_prepared(
        &self,
        prepared: PreparedSpawn,
        request: SubagentRequest,
    ) -> Result<SubagentSnapshot, SubagentError> {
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
            model: Some(prepared.model_policy.model.clone()),
            model_source: Some(prepared.model_policy.source.as_str().to_owned()),
            worktree: None,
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
        let outcome = run_child(
            &loop_impl,
            &prepared.child.id,
            request.prompt,
            cancel,
            prepared.model_policy.clone(),
            prepared.worktree_path(),
        )
        .await;
        let worktree = self
            .settle_isolation(&prepared.parent, prepared.worktree.as_ref())
            .await;
        let status = status_of(&outcome);
        let model_error = outcome
            .model_failure_code
            .as_ref()
            .map(|code| model_unavailable(&prepared, code).to_string());
        let snapshot = {
            let mut state = self.lock_state();
            state.update_terminal(TerminalUpdate {
                session_id: prepared.child.id.clone(),
                status,
                model_calls: outcome.model_calls,
                final_response: outcome.final_response,
                error: model_error.or(outcome.error),
                worktree,
                finished_at_ms: SystemClock.now_ms(),
            })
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
