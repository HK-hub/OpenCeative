//! 每会话单活 turn 注册表、取消令牌与 RAII 守卫。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tokio::sync::watch;

use crate::domain::repositories::{
    EventRepository, Repositories, RunSnapshotRepository, UnitOfWorkFactory,
};
use crate::harness::clock::{Clock, SystemClock};
use crate::harness::error::HarnessError;

use super::error::TurnError;
use super::ports::TurnCoordinator;
use super::recovery::recover_incomplete;
use super::types::{AgentLoopFuture, RecoveryReport};

/// 管理每个会话至多一个运行中 turn 的注册表，并负责快照恢复。
pub struct TurnRegistry {
    pub(super) active: Mutex<HashMap<String, watch::Sender<bool>>>,
    pub(super) exclusive: Mutex<HashMap<String, watch::Sender<()>>>,
    pub(super) snapshots: Option<Arc<dyn RunSnapshotRepository>>,
    pub(super) events: Option<Arc<dyn EventRepository>>,
    pub(super) unit_of_work: Option<Arc<dyn UnitOfWorkFactory>>,
    pub(super) clock: Arc<dyn Clock>,
}

impl Default for TurnRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl TurnRegistry {
    /// 创建仅内存登记的 turn 注册表。
    pub fn new() -> Self {
        Self {
            active: Mutex::new(HashMap::new()),
            exclusive: Mutex::new(HashMap::new()),
            snapshots: None,
            events: None,
            unit_of_work: None,
            clock: Arc::new(SystemClock),
        }
    }

    /// 创建支持崩溃恢复的 turn 注册表。
    pub fn with_recovery(repositories: &Repositories, clock: Arc<dyn Clock>) -> Self {
        Self {
            active: Mutex::new(HashMap::new()),
            exclusive: Mutex::new(HashMap::new()),
            snapshots: Some(repositories.run_snapshots.clone()),
            events: Some(repositories.events.clone()),
            unit_of_work: Some(repositories.unit_of_work.clone()),
            clock,
        }
    }

    /// 尝试为会话登记一个 turn；已有运行中 turn 时返回 `ActiveTurnExists`。
    pub fn try_start(
        self: &Arc<Self>,
        session_id: &str,
    ) -> Result<(watch::Receiver<bool>, TurnGuard), HarnessError> {
        let mut active = self.lock_active();
        if active.contains_key(session_id) {
            return Err(HarnessError::ActiveTurnExists);
        }
        {
            let exclusive = self.lock_exclusive();
            if exclusive.contains_key(session_id) {
                return Err(HarnessError::ActiveTurnExists);
            }
        }
        let (cancel_tx, cancel_rx) = watch::channel(false);
        active.insert(session_id.to_owned(), cancel_tx);
        drop(active);
        Ok((
            cancel_rx,
            TurnGuard {
                registry: Arc::clone(self),
                session_id: session_id.to_owned(),
            },
        ))
    }

    /// 获取会话级非 turn 独占守卫（检查点恢复、分叉等操作使用）。
    ///
    /// 有活动 turn 或其他独占操作时返回 [`HarnessError::ActiveTurnExists`]。
    pub fn try_acquire_exclusive(
        self: &Arc<Self>,
        session_id: &str,
    ) -> Result<SessionExclusiveGuard, HarnessError> {
        let active = self.lock_active();
        if active.contains_key(session_id) {
            return Err(HarnessError::ActiveTurnExists);
        }
        let mut exclusive = self.lock_exclusive();
        if exclusive.contains_key(session_id) {
            return Err(HarnessError::ActiveTurnExists);
        }
        let (done_tx, _done_rx) = watch::channel(());
        exclusive.insert(session_id.to_owned(), done_tx);
        drop(exclusive);
        drop(active);
        Ok(SessionExclusiveGuard {
            registry: Arc::clone(self),
            session_id: session_id.to_owned(),
        })
    }

    /// 向运行中的 turn 发送取消信号；没有运行中 turn 时返回 `false`。
    pub fn cancel(&self, session_id: &str) -> bool {
        let active = self.lock_active();
        match active.get(session_id) {
            Some(cancel_tx) => {
                let _ = cancel_tx.send(true);
                true
            }
            None => false,
        }
    }

    /// 等待指定会话当前活动 turn 结束；会话空闲时立即返回。
    ///
    /// 通过订阅活动登记项的取消通道实现：守卫析构移除条目并释放发送端时
    /// `changed()` 返回错误，从而唤醒等待者。若等待期间有新 turn 开始，
    /// 调用方需重新尝试取得守卫。
    pub async fn wait_idle(&self, session_id: &str) {
        loop {
            let active_receiver = {
                let active = self.lock_active();
                active.get(session_id).map(watch::Sender::subscribe)
            };
            if let Some(mut receiver) = active_receiver {
                let _ = receiver.changed().await;
                continue;
            }
            let exclusive_receiver = {
                let exclusive = self.lock_exclusive();
                exclusive.get(session_id).map(watch::Sender::subscribe)
            };
            if let Some(mut receiver) = exclusive_receiver {
                let _ = receiver.changed().await;
                continue;
            }
            return;
        }
    }

    fn lock_exclusive(&self) -> std::sync::MutexGuard<'_, HashMap<String, watch::Sender<()>>> {
        self.exclusive
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn lock_active(&self) -> std::sync::MutexGuard<'_, HashMap<String, watch::Sender<bool>>> {
        self.active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl TurnCoordinator for TurnRegistry {
    fn cancel_turn(&self, session_id: &str) -> bool {
        self.cancel(session_id)
    }

    fn recover_turns(&self) -> AgentLoopFuture<'_, Result<RecoveryReport, TurnError>> {
        Box::pin(async move {
            recover_incomplete(
                self.snapshots.as_ref(),
                self.events.as_ref(),
                self.unit_of_work.as_ref(),
                &self.clock,
            )
            .await
        })
    }
}

/// 活动 turn 的 RAII 守卫；析构时从注册表移除会话条目。
pub struct TurnGuard {
    registry: Arc<TurnRegistry>,
    session_id: String,
}

/// 非 turn 会话独占操作守卫；析构时释放独占锁并唤醒等待者。
pub struct SessionExclusiveGuard {
    registry: Arc<TurnRegistry>,
    session_id: String,
}

impl Drop for SessionExclusiveGuard {
    fn drop(&mut self) {
        let mut exclusive = self
            .registry
            .exclusive
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        exclusive.remove(&self.session_id);
    }
}

impl Drop for TurnGuard {
    fn drop(&mut self) {
        let mut active = self
            .registry
            .active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        active.remove(&self.session_id);
    }
}
