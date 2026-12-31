//! 默认会话 runner：每会话单 worker、wake kick 与持久 doorbell 恢复。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::{Notify, watch};

use crate::domain::repositories::{Repositories, WakeSource};
use crate::harness::clock::Clock;
use crate::harness::driver::{AgentLoopFactory, TurnRegistry};
use crate::harness::error::HarnessError;
use crate::harness::hooks::HookRegistry;
use crate::harness::provider::ChatProvider;
use crate::harness::session_scope::SessionSettingsResolver;
use crate::harness::settings::SettingsProvider;
use crate::harness::telemetry::TelemetrySink;

use super::{SessionRecoveryReport, SessionRunner, SessionRunnerFuture, SessionTurnPermit};

const WAKE_STARTED_METRIC: &str = "wake.started";
const WAKE_SKIPPED_BUSY_METRIC: &str = "wake.skipped_busy";
const SOURCE_ATTR: &str = "source";

/// 构造 [`DefaultSessionRunner`] 的端口集合。
pub struct SessionRunnerDeps {
    /// 统一 AgentLoop 工厂（所有 turn 共用运行时/执行器/策略/Hooks）。
    pub factory: Arc<AgentLoopFactory>,
    /// 每会话单活 turn 注册表。
    pub turns: Arc<TurnRegistry>,
    /// 仓储集合（Inbox/doorbell/会话/消息）。
    pub repositories: Repositories,
    /// 会话作用域设置解析器。
    pub scope_resolver: Arc<dyn SessionSettingsResolver>,
    /// 遥测接收器。
    pub telemetry: Arc<dyn TelemetrySink>,
    /// 时钟端口。
    pub clock: Arc<dyn Clock>,
}

/// 默认会话 runner 的可克隆句柄。
#[derive(Clone)]
pub struct DefaultSessionRunner {
    pub(super) inner: Arc<SessionRunnerInner>,
}

pub(super) struct SessionRunnerInner {
    pub(super) factory: Arc<AgentLoopFactory>,
    pub(super) turns: Arc<TurnRegistry>,
    pub(super) repositories: Repositories,
    pub(super) scope_resolver: Arc<dyn SessionSettingsResolver>,
    pub(super) telemetry: Arc<dyn TelemetrySink>,
    pub(super) clock: Arc<dyn Clock>,
    pub(super) states: Mutex<HashMap<String, Arc<SessionState>>>,
    pub(super) shutdown: watch::Sender<bool>,
}

pub(super) struct SessionState {
    pub(super) notify: Arc<Notify>,
    pub(super) pending: AtomicBool,
}

impl DefaultSessionRunner {
    /// 以统一端口创建 runner。
    pub fn new(deps: SessionRunnerDeps) -> Self {
        let (shutdown, _) = watch::channel(false);
        Self {
            inner: Arc::new(SessionRunnerInner {
                factory: deps.factory,
                turns: deps.turns,
                repositories: deps.repositories,
                scope_resolver: deps.scope_resolver,
                telemetry: deps.telemetry,
                clock: deps.clock,
                states: Mutex::new(HashMap::new()),
                shutdown,
            }),
        }
    }

    /// 关闭所有会话 worker；等待中的 drain 会被取消。
    pub fn shutdown(&self) {
        self.inner.shutdown.send_replace(true);
        self.inner
            .states
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }
}

impl SessionRunnerInner {
    pub(super) fn try_start_inner(
        &self,
        session_id: &str,
        source: WakeSource,
    ) -> Result<Option<SessionTurnPermit>, HarnessError> {
        let attrs = [(SOURCE_ATTR, source.as_str())];
        match self.turns.try_start(session_id) {
            Ok((cancel, guard)) => {
                self.telemetry.counter(WAKE_STARTED_METRIC, 1, &attrs);
                Ok(Some(SessionTurnPermit {
                    factory: Arc::clone(&self.factory),
                    telemetry: Arc::clone(&self.telemetry),
                    source,
                    session_id: session_id.to_owned(),
                    cancel,
                    guard,
                }))
            }
            Err(HarnessError::ActiveTurnExists) => {
                self.telemetry.counter(WAKE_SKIPPED_BUSY_METRIC, 1, &attrs);
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    pub(super) fn lock_states(
        &self,
    ) -> std::sync::MutexGuard<'_, HashMap<String, Arc<SessionState>>> {
        self.states.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn notify_worker(self: &Arc<Self>, session_id: &str) {
        if *self.shutdown.borrow() {
            return;
        }
        let (state, spawn) = {
            let mut states = self.lock_states();
            match states.get(session_id) {
                Some(state) => {
                    state.pending.store(true, Ordering::SeqCst);
                    (Arc::clone(state), false)
                }
                None => {
                    let state = Arc::new(SessionState {
                        notify: Arc::new(Notify::new()),
                        pending: AtomicBool::new(true),
                    });
                    states.insert(session_id.to_owned(), Arc::clone(&state));
                    (state, true)
                }
            }
        };
        if spawn {
            let inner = Arc::clone(self);
            let owned_id = session_id.to_owned();
            let task_state = Arc::clone(&state);
            tokio::spawn(async move {
                inner.run_session_loop(owned_id, task_state).await;
            });
        }
        state.notify.notify_one();
    }
}

impl SessionRunner for DefaultSessionRunner {
    fn settings(&self) -> &Arc<dyn SettingsProvider> {
        self.inner.factory.settings()
    }

    fn provider(&self) -> &Arc<dyn ChatProvider> {
        self.inner.factory.provider()
    }

    fn hooks(&self) -> &Arc<HookRegistry> {
        self.inner.factory.hooks()
    }

    fn clock(&self) -> &Arc<dyn Clock> {
        &self.inner.clock
    }

    fn request_wake(&self, session_id: &str, source: WakeSource) {
        let session_id = session_id.to_owned();
        let inner = Arc::clone(&self.inner);
        drop(tokio::spawn(async move {
            if *inner.shutdown.borrow() {
                return;
            }
            if let Err(error) = inner
                .repositories
                .session_runner
                .mark_wake(&session_id, source, inner.clock.now_ms())
                .await
            {
                tracing::warn!(
                    error = %error,
                    session_id = %session_id,
                    source = source.as_str(),
                    "写入会话唤醒 doorbell 失败"
                );
                return;
            }
            inner.notify_worker(&session_id);
        }));
    }

    fn try_start(
        &self,
        session_id: &str,
        source: WakeSource,
    ) -> Result<Option<SessionTurnPermit>, HarnessError> {
        self.inner.try_start_inner(session_id, source)
    }

    fn wait_idle<'a>(&'a self, session_id: &'a str) -> SessionRunnerFuture<'a, ()> {
        Box::pin(async move { self.inner.turns.wait_idle(session_id).await })
    }

    fn recover_pending(
        &self,
    ) -> SessionRunnerFuture<'_, Result<SessionRecoveryReport, HarnessError>> {
        let inner = Arc::clone(&self.inner);
        Box::pin(async move {
            let mut sessions = std::collections::BTreeSet::new();
            for id in inner
                .repositories
                .session_runner
                .list_wake_sessions()
                .await?
            {
                sessions.insert(id);
            }
            let now = inner.clock.now_ms();
            for id in inner.repositories.inbox.list_pending_session_ids().await? {
                inner
                    .repositories
                    .session_runner
                    .mark_wake(&id, WakeSource::Inbox, now)
                    .await?;
                sessions.insert(id);
            }
            for id in &sessions {
                inner.notify_worker(id);
            }
            Ok(SessionRecoveryReport {
                sessions: sessions.into_iter().collect(),
            })
        })
    }
}
