//! 跨连接审批代理：维护待审批请求并通过 oneshot 唤醒执行器。

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use oc_protocol::ApprovalDecision;
use tokio::sync::{oneshot, watch};

use super::ports::ApprovalGateway;
use super::types::{ApprovalError, ApprovalPrompt};
use crate::harness::clock::{Clock, SystemClock};

struct PendingApproval {
    session_id: String,
    controller_epoch: Option<u64>,
    expires_at_ms: Option<u64>,
    reply: oneshot::Sender<ApprovalDecision>,
}

/// 跨连接共享的审批代理；`approval.respond` 通过它唤醒等待中的执行器。
pub struct ApprovalBroker {
    pending: Mutex<HashMap<String, PendingApproval>>,
    clock: Arc<dyn Clock>,
}

impl Default for ApprovalBroker {
    fn default() -> Self {
        Self::new()
    }
}

impl ApprovalBroker {
    /// 使用系统时钟创建空审批代理。
    pub fn new() -> Self {
        Self::with_clock(Arc::new(SystemClock))
    }

    /// 使用自定义时钟创建空审批代理（用于过期测试）。
    pub fn with_clock(clock: Arc<dyn Clock>) -> Self {
        Self {
            pending: Mutex::new(HashMap::new()),
            clock,
        }
    }

    /// 判断指定审批是否可以由给定 controller epoch 解决；不会消费请求。
    pub fn can_resolve(&self, session_id: &str, approval_id: &str, lease_epoch: u64) -> bool {
        let pending = self.lock_pending();
        let Some(entry) = pending.get(approval_id) else {
            return false;
        };
        self.entry_matches(entry, session_id, lease_epoch)
    }

    /// 解决一条待审批请求；会话/epoch 不匹配或已过期时返回 `false`。
    pub fn resolve(
        &self,
        session_id: &str,
        approval_id: &str,
        lease_epoch: u64,
        decision: ApprovalDecision,
    ) -> bool {
        let mut pending = self.lock_pending();
        let matches = pending
            .get(approval_id)
            .is_some_and(|entry| self.entry_matches(entry, session_id, lease_epoch));
        if !matches {
            return false;
        }
        pending
            .remove(approval_id)
            .is_some_and(|entry| entry.reply.send(decision).is_ok())
    }

    /// 清理全部已过期待审批请求并返回其标识。
    pub fn expire_pending(&self, now_ms: u64) -> Vec<String> {
        let mut pending = self.lock_pending();
        let expired: Vec<String> = pending
            .iter()
            .filter(|(_, entry)| entry.expires_at_ms.is_some_and(|expires| expires <= now_ms))
            .map(|(id, _)| id.clone())
            .collect();
        for id in &expired {
            pending.remove(id);
        }
        expired
    }

    /// 返回当前待审批请求数量，主要用于诊断与测试。
    pub fn pending_count(&self) -> usize {
        self.lock_pending().len()
    }

    fn lock_pending(&self) -> std::sync::MutexGuard<'_, HashMap<String, PendingApproval>> {
        self.pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn entry_matches(&self, entry: &PendingApproval, session_id: &str, lease_epoch: u64) -> bool {
        entry.session_id == session_id
            && entry
                .controller_epoch
                .is_none_or(|expected| expected == lease_epoch)
            && entry
                .expires_at_ms
                .is_none_or(|expires| expires > self.clock.now_ms())
    }

    fn remove_pending(&self, approval_id: &str) {
        self.lock_pending().remove(approval_id);
    }

    async fn wait_for_decision(
        &self,
        approval_id: &str,
        reply_rx: oneshot::Receiver<ApprovalDecision>,
        cancel: &mut watch::Receiver<bool>,
        wait_duration: Option<Duration>,
    ) -> Result<ApprovalDecision, ApprovalError> {
        match wait_duration {
            Some(duration) => {
                tokio::select! {
                    decision = reply_rx => decision.map_err(|_| ApprovalError::Closed),
                    _ = cancel.changed() => {
                        self.remove_pending(approval_id);
                        Err(ApprovalError::Cancelled)
                    }
                    _ = tokio::time::sleep(duration) => {
                        self.remove_pending(approval_id);
                        Err(ApprovalError::Expired)
                    }
                }
            }
            None => {
                tokio::select! {
                    decision = reply_rx => decision.map_err(|_| ApprovalError::Closed),
                    _ = cancel.changed() => {
                        self.remove_pending(approval_id);
                        Err(ApprovalError::Cancelled)
                    }
                }
            }
        }
    }
}

impl ApprovalGateway for ApprovalBroker {
    fn request_approval(
        &self,
        prompt: ApprovalPrompt,
        mut cancel: watch::Receiver<bool>,
    ) -> Pin<Box<dyn Future<Output = Result<ApprovalDecision, ApprovalError>> + Send + '_>> {
        Box::pin(async move {
            if *cancel.borrow() {
                return Err(ApprovalError::Cancelled);
            }
            let now = self.clock.now_ms();
            if prompt.expires_at_ms.is_some_and(|expires| expires <= now) {
                return Err(ApprovalError::Expired);
            }
            let wait_duration = prompt
                .expires_at_ms
                .map(|expires| Duration::from_millis(expires.saturating_sub(now)));
            let approval_id = prompt.id.clone();
            let (reply_tx, reply_rx) = oneshot::channel();
            self.lock_pending().insert(
                approval_id.clone(),
                PendingApproval {
                    session_id: prompt.session_id,
                    controller_epoch: prompt.controller_epoch,
                    expires_at_ms: prompt.expires_at_ms,
                    reply: reply_tx,
                },
            );
            self.wait_for_decision(&approval_id, reply_rx, &mut cancel, wait_duration)
                .await
        })
    }
}
