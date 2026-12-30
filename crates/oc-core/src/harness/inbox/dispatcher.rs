//! 每会话单任务 Inbox 调度器：合并唤醒、等待空闲、按批次启动 turn。

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::{Notify, watch};

use oc_protocol::Session;

use crate::harness::Harness;
use crate::harness::driver::StateMachineAgentLoop;
use crate::harness::error::HarnessError;
use crate::harness::settings::{HarnessSettings, SettingsProvider};

use super::ports::SessionInboxDispatcher;

/// 默认单会话串行 Inbox 调度器。
#[derive(Clone)]
pub struct DefaultInboxDispatcher {
    harness: Harness,
    tasks: Arc<Mutex<HashMap<String, Arc<Notify>>>>,
    shutdown: watch::Sender<bool>,
}

impl DefaultInboxDispatcher {
    /// 基于已装配 Harness 创建调度器。
    pub fn new(harness: Harness) -> Self {
        let (shutdown, _) = watch::channel(false);
        Self {
            harness,
            tasks: Arc::new(Mutex::new(HashMap::new())),
            shutdown,
        }
    }

    /// 关闭所有会话调度任务。
    pub fn shutdown(&self) {
        self.shutdown.send_replace(true);
        let mut tasks = self.tasks.lock().unwrap_or_else(PoisonError::into_inner);
        tasks.clear();
    }

    fn notify_for(&self, session_id: &str) -> Arc<Notify> {
        let mut tasks = self.tasks.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(notify) = tasks.get(session_id) {
            return Arc::clone(notify);
        }
        let notify = Arc::new(Notify::new());
        tasks.insert(session_id.to_owned(), Arc::clone(&notify));
        drop(tasks);
        let worker = self.clone();
        let owned_id = session_id.to_owned();
        let task_notify = Arc::clone(&notify);
        tokio::spawn(async move {
            worker.run_session_loop(owned_id, task_notify).await;
        });
        notify
    }

    async fn run_session_loop(&self, session_id: String, notify: Arc<Notify>) {
        let mut shutdown = self.shutdown.subscribe();
        loop {
            if *shutdown.borrow() {
                break;
            }
            tokio::select! {
                _ = shutdown.changed() => break,
                _ = notify.notified() => {}
            }
            while !*shutdown.borrow() {
                if !self.process_once(&session_id).await {
                    break;
                }
            }
        }
        let mut tasks = self.tasks.lock().unwrap_or_else(PoisonError::into_inner);
        if tasks
            .get(&session_id)
            .is_some_and(|current| Arc::ptr_eq(current, &notify))
        {
            tasks.remove(&session_id);
        }
    }

    async fn process_once(&self, session_id: &str) -> bool {
        let Some((session, settings)) = self.session_and_settings(session_id).await else {
            return false;
        };
        if self.is_paused(session_id).await {
            return false;
        }
        if settings.inbox.require_controller && session.controller.is_none() {
            return false;
        }
        if !self.has_idle_batch(session_id).await {
            return false;
        }
        self.drive_turn(session_id).await
    }

    async fn session_and_settings(
        &self,
        session_id: &str,
    ) -> Option<(Session, Arc<HarnessSettings>)> {
        let session = match self
            .harness
            .repositories
            .sessions
            .get_session(session_id)
            .await
        {
            Ok(Some(session)) => session,
            Ok(None) => return None,
            Err(error) => {
                tracing::warn!(error = %error, session_id = %session_id, "Inbox 调度读取会话失败");
                return None;
            }
        };
        match self
            .harness
            .loop_runtime
            .scope_resolver
            .resolve(&session, self.harness.settings.snapshot())
            .await
        {
            Ok(resolved) => Some((session, resolved.settings)),
            Err(error) => {
                tracing::warn!(error = %error, session_id = %session_id, "Inbox 调度解析设置失败");
                None
            }
        }
    }

    async fn is_paused(&self, session_id: &str) -> bool {
        match self
            .harness
            .repositories
            .inbox
            .inbox_state(session_id)
            .await
        {
            Ok(Some(_)) => true,
            Ok(None) => false,
            Err(error) => {
                tracing::warn!(error = %error, session_id = %session_id, "Inbox 调度读取暂停状态失败");
                true
            }
        }
    }

    async fn has_idle_batch(&self, session_id: &str) -> bool {
        match self
            .harness
            .repositories
            .inbox
            .select_idle_batch(session_id)
            .await
        {
            Ok(batch) => !batch.is_empty(),
            Err(error) => {
                tracing::warn!(error = %error, session_id = %session_id, "Inbox 调度选择批次失败");
                false
            }
        }
    }

    async fn drive_turn(&self, session_id: &str) -> bool {
        let (cancel_rx, guard) = match self.harness.turns.try_start(session_id) {
            Ok(started) => started,
            Err(HarnessError::ActiveTurnExists) => {
                self.harness.turns.wait_idle(session_id).await;
                return true;
            }
            Err(error) => {
                tracing::warn!(error = %error, session_id = %session_id, "Inbox 调度无法登记 turn");
                return false;
            }
        };
        let driver = StateMachineAgentLoop::from_harness(&self.harness);
        let result = driver.run_inbox_turn(session_id, cancel_rx).await;
        drop(guard);
        match result {
            Ok(_) => true,
            Err(error) => {
                tracing::warn!(
                    error = %error,
                    session_id = %session_id,
                    "Inbox 调度 turn 未完成，保留 pending 等待显式唤醒"
                );
                false
            }
        }
    }
}

impl SessionInboxDispatcher for DefaultInboxDispatcher {
    fn wake(&self, session_id: &str) {
        let notify = self.notify_for(session_id);
        notify.notify_one();
    }
}
