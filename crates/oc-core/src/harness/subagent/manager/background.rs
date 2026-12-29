//! 后台子代理启动与工作线程：登记、运行、终态更新、事件与完成回灌。

use tokio::sync::watch;

use crate::harness::clock::{Clock, SystemClock};

use super::super::child::run_child;
use super::super::notification;
use super::super::state::BackgroundEntry;
use super::super::types::{SubagentError, SubagentRequest, SubagentSnapshot, SubagentStatus};
use super::DefaultSubagentManager;
use super::support::{PreparedSpawn, status_of};

impl DefaultSubagentManager {
    pub(super) async fn start_background(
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
