//! 会话 drain 循环：doorbell 读取、可运行性判断、busy 策略与 worker 生命周期。

use std::sync::Arc;
use std::sync::atomic::Ordering;

use oc_protocol::Session;
use tokio::sync::watch;

use crate::domain::repositories::WakeSource;
use crate::harness::error::HarnessError;
use crate::harness::settings::HarnessSettings;

use super::runner::{SessionRunnerInner, SessionState};

struct DrainPlan {
    source: WakeSource,
    inbox: bool,
    wait_idle: bool,
}

impl SessionRunnerInner {
    /// 每会话唯一 worker：等待 kick，持续 drain 直到空闲或关闭。
    pub(super) async fn run_session_loop(
        self: Arc<Self>,
        session_id: String,
        state: Arc<SessionState>,
    ) {
        let mut shutdown = self.shutdown.subscribe();
        if *shutdown.borrow() {
            self.remove_state_if_current(&session_id, &state);
            return;
        }
        tokio::select! {
            _ = shutdown.changed() => {
                self.remove_state_if_current(&session_id, &state);
                return;
            }
            _ = state.notify.notified() => {}
        }
        loop {
            if *shutdown.borrow() {
                break;
            }
            state.pending.store(false, Ordering::SeqCst);
            let mut more = true;
            while more && !*shutdown.borrow() {
                match self.drain_step(&session_id, &mut shutdown).await {
                    Ok(continue_drain) => more = continue_drain,
                    Err(error) => {
                        tracing::warn!(
                            error = %error,
                            session_id = %session_id,
                            "会话 runner drain 失败"
                        );
                        more = false;
                    }
                }
            }
            if !self.keep_state_if_pending(&session_id, &state) {
                break;
            }
        }
        self.remove_state_if_current(&session_id, &state);
    }

    fn keep_state_if_pending(&self, session_id: &str, state: &Arc<SessionState>) -> bool {
        let mut states = self.lock_states();
        if !states
            .get(session_id)
            .is_some_and(|current| Arc::ptr_eq(current, state))
        {
            return false;
        }
        if state.pending.load(Ordering::SeqCst) {
            return true;
        }
        states.remove(session_id);
        false
    }

    fn remove_state_if_current(&self, session_id: &str, state: &Arc<SessionState>) {
        let mut states = self.lock_states();
        if states
            .get(session_id)
            .is_some_and(|current| Arc::ptr_eq(current, state))
        {
            states.remove(session_id);
        }
    }

    async fn drain_step(
        &self,
        session_id: &str,
        shutdown: &mut watch::Receiver<bool>,
    ) -> Result<bool, HarnessError> {
        let Some((session, settings)) = self.session_and_settings(session_id).await? else {
            return Ok(false);
        };
        let wakes = self
            .repositories
            .session_runner
            .list_wakes(session_id)
            .await?;
        let inbox_ready = self.inbox_ready(session_id, &session, &settings).await?;
        let Some(plan) = plan_drain(inbox_ready, &wakes) else {
            if !wakes.is_empty() {
                self.clear_wakes(session_id).await;
            }
            return Ok(false);
        };
        let permit = match self.try_start_inner(session_id, plan.source)? {
            Some(permit) => permit,
            None if plan.wait_idle => {
                if !self.wait_idle_or_shutdown(session_id, shutdown).await {
                    return Ok(false);
                }
                return Ok(true);
            }
            None => {
                self.clear_wakes(session_id).await;
                return Ok(false);
            }
        };
        self.clear_wakes(session_id).await;
        let result = if plan.inbox {
            permit.run_inbox().await
        } else {
            permit.run_injected().await
        };
        log_turn_result(session_id, plan.source, &result);
        Ok(result.is_ok())
    }

    async fn clear_wakes(&self, session_id: &str) {
        let _ = self
            .repositories
            .session_runner
            .take_wakes(session_id)
            .await;
    }

    async fn session_and_settings(
        &self,
        session_id: &str,
    ) -> Result<Option<(Session, Arc<HarnessSettings>)>, HarnessError> {
        let Some(session) = self.repositories.sessions.get_session(session_id).await? else {
            return Ok(None);
        };
        let base = self.factory.settings().snapshot();
        let resolved = self.scope_resolver.resolve(&session, base).await?;
        Ok(Some((session, resolved.settings)))
    }

    async fn inbox_ready(
        &self,
        session_id: &str,
        session: &Session,
        settings: &HarnessSettings,
    ) -> Result<bool, HarnessError> {
        if self
            .repositories
            .inbox
            .inbox_state(session_id)
            .await?
            .is_some()
        {
            return Ok(false);
        }
        if settings.inbox.require_controller && session.controller.is_none() {
            return Ok(false);
        }
        Ok(!self
            .repositories
            .inbox
            .select_idle_batch(session_id)
            .await?
            .is_empty())
    }

    async fn wait_idle_or_shutdown(
        &self,
        session_id: &str,
        shutdown: &mut watch::Receiver<bool>,
    ) -> bool {
        let idle = self.turns.wait_idle(session_id);
        tokio::pin!(idle);
        tokio::select! {
            _ = &mut idle => !*shutdown.borrow(),
            _ = shutdown.changed() => false,
        }
    }
}

fn plan_drain(inbox_ready: bool, wakes: &[WakeSource]) -> Option<DrainPlan> {
    let injected: Vec<WakeSource> = wakes
        .iter()
        .copied()
        .filter(|source| *source != WakeSource::Inbox)
        .collect();
    if !inbox_ready && injected.is_empty() {
        return None;
    }
    let mut candidates = injected.clone();
    if inbox_ready {
        candidates.push(WakeSource::Inbox);
    }
    let source = candidates
        .into_iter()
        .max_by_key(|source| source.priority())
        .unwrap_or(WakeSource::Inbox);
    let wait_idle = inbox_ready || injected.iter().any(|source| source.waits_for_idle());
    Some(DrainPlan {
        source,
        inbox: inbox_ready,
        wait_idle,
    })
}

fn log_turn_result(
    session_id: &str,
    source: WakeSource,
    result: &Result<oc_protocol::TurnStartResult, HarnessError>,
) {
    if let Err(error) = result {
        tracing::warn!(
            error = %error,
            session_id = %session_id,
            source = source.as_str(),
            "会话 runner 执行的 turn 失败"
        );
    }
}
