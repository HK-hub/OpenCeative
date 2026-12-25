//! 审批端口与交互式审批代理。
//!
//! Driver 只依赖 [`ApprovalGateway`]；RPC 运行时使用 [`ApprovalBroker`]，
//! 审批请求绑定 `(session, run, tool_call, call_index, arguments_digest,
//! controller_epoch, expires_at_ms)`，由持有有效 controller 租约的连接
//! 通过 `approval.respond` 完成审批。

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use oc_protocol::{ApprovalDecision, ApprovalRisk};
use tokio::sync::{oneshot, watch};

use crate::harness::clock::{Clock, SystemClock};

/// 默认审批有效期：10 分钟。
pub const DEFAULT_APPROVAL_TTL_MS: u64 = 10 * 60 * 1_000;

/// 发送给审批网关的提示与绑定信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalPrompt {
    /// 唯一审批请求标识。
    pub id: String,
    /// 所属会话。
    pub session_id: String,
    /// 所属 Agent run。
    pub run_id: String,
    /// 关联的 Provider 工具调用标识。
    pub tool_call_id: String,
    /// 工具名称。
    pub tool_name: String,
    /// 风险等级。
    pub risk: ApprovalRisk,
    /// 供人阅读的审批摘要。
    pub summary: String,
    /// 工具调用序号，用于绑定单次调用。
    pub call_index: u32,
    /// 规范化参数摘要（SHA-256 hex）。
    pub arguments_digest: String,
    /// 审批发起时会话的 controller 租约 epoch。
    pub controller_epoch: Option<u64>,
    /// 过期时间，UTC Unix 毫秒；`None` 表示不过期。
    pub expires_at_ms: Option<u64>,
}

/// 审批网关错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ApprovalError {
    /// 等待审批期间运行被取消。
    #[error("审批等待已取消")]
    Cancelled,
    /// 审批通道已关闭或请求失效。
    #[error("审批请求已关闭或失效")]
    Closed,
    /// 审批已超过有效期。
    #[error("审批请求已过期")]
    Expired,
}

/// Driver/Executor 使用的审批端口。
pub trait ApprovalGateway: Send + Sync {
    /// 请求人工审批，并在决定、取消、过期或通道关闭后返回。
    fn request_approval(
        &self,
        prompt: ApprovalPrompt,
        cancel: watch::Receiver<bool>,
    ) -> Pin<Box<dyn Future<Output = Result<ApprovalDecision, ApprovalError>> + Send + '_>>;
}

/// 用于确定性测试的固定结果审批网关。
#[derive(Debug, Clone)]
pub struct AutoApprovalGateway {
    decision: ApprovalDecision,
}

impl AutoApprovalGateway {
    /// 创建始终返回同一决定的审批网关。
    pub fn new(decision: ApprovalDecision) -> Self {
        Self { decision }
    }
}

impl ApprovalGateway for AutoApprovalGateway {
    fn request_approval(
        &self,
        prompt: ApprovalPrompt,
        cancel: watch::Receiver<bool>,
    ) -> Pin<Box<dyn Future<Output = Result<ApprovalDecision, ApprovalError>> + Send + '_>> {
        let decision = self.decision;
        Box::pin(async move {
            if *cancel.borrow() {
                return Err(ApprovalError::Cancelled);
            }
            if let Some(expires_at_ms) = prompt.expires_at_ms
                && expires_at_ms <= SystemClock.now_ms()
            {
                return Err(ApprovalError::Expired);
            }
            Ok(decision)
        })
    }
}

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
        let pending = self
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(entry) = pending.get(approval_id) else {
            return false;
        };
        let epoch_matches = entry
            .controller_epoch
            .is_none_or(|expected| expected == lease_epoch);
        let not_expired = entry
            .expires_at_ms
            .is_none_or(|expires| expires > self.clock.now_ms());
        entry.session_id == session_id && epoch_matches && not_expired
    }

    /// 解决一条待审批请求；会话/epoch 不匹配或已过期时返回 `false`。
    pub fn resolve(
        &self,
        session_id: &str,
        approval_id: &str,
        lease_epoch: u64,
        decision: ApprovalDecision,
    ) -> bool {
        let mut pending = self
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let matches = pending.get(approval_id).is_some_and(|entry| {
            entry.session_id == session_id
                && entry
                    .controller_epoch
                    .is_none_or(|expected| expected == lease_epoch)
                && entry
                    .expires_at_ms
                    .is_none_or(|expires| expires > self.clock.now_ms())
        });
        if !matches {
            return false;
        }
        match pending.remove(approval_id) {
            Some(entry) => entry.reply.send(decision).is_ok(),
            None => false,
        }
    }

    /// 清理全部已过期待审批请求并返回其标识。
    pub fn expire_pending(&self, now_ms: u64) -> Vec<String> {
        let mut pending = self
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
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
        self.pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len()
    }
}

impl ApprovalGateway for ApprovalBroker {
    fn request_approval(
        &self,
        prompt: ApprovalPrompt,
        cancel: watch::Receiver<bool>,
    ) -> Pin<Box<dyn Future<Output = Result<ApprovalDecision, ApprovalError>> + Send + '_>> {
        Box::pin(async move {
            if *cancel.borrow() {
                return Err(ApprovalError::Cancelled);
            }
            let now = self.clock.now_ms();
            let wait_duration = prompt.expires_at_ms.map(|expires| {
                let remaining = expires.saturating_sub(now);
                Duration::from_millis(remaining)
            });
            if prompt.expires_at_ms.is_some_and(|expires| expires <= now) {
                return Err(ApprovalError::Expired);
            }
            let approval_id = prompt.id.clone();
            let (reply_tx, reply_rx) = oneshot::channel();
            self.pending
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(
                    approval_id.clone(),
                    PendingApproval {
                        session_id: prompt.session_id,
                        controller_epoch: prompt.controller_epoch,
                        expires_at_ms: prompt.expires_at_ms,
                        reply: reply_tx,
                    },
                );

            let mut cancel = cancel;
            let remove = || {
                self.pending
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .remove(&approval_id);
            };
            match wait_duration {
                Some(duration) => {
                    tokio::select! {
                        decision = reply_rx => decision.map_err(|_| ApprovalError::Closed),
                        _ = cancel.changed() => {
                            remove();
                            Err(ApprovalError::Cancelled)
                        }
                        _ = tokio::time::sleep(duration) => {
                            remove();
                            Err(ApprovalError::Expired)
                        }
                    }
                }
                None => {
                    tokio::select! {
                        decision = reply_rx => decision.map_err(|_| ApprovalError::Closed),
                        _ = cancel.changed() => {
                            remove();
                            Err(ApprovalError::Cancelled)
                        }
                    }
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use oc_protocol::{ApprovalDecision, ApprovalRisk};

    use super::{ApprovalBroker, ApprovalGateway, ApprovalPrompt};
    use crate::harness::clock::ManualClock;

    fn prompt(id: &str) -> ApprovalPrompt {
        ApprovalPrompt {
            id: id.to_owned(),
            session_id: "session-1".to_owned(),
            run_id: "run-1".to_owned(),
            tool_call_id: "call-1".to_owned(),
            tool_name: "write_file".to_owned(),
            risk: ApprovalRisk::Medium,
            summary: "写入文件".to_owned(),
            call_index: 0,
            arguments_digest: "digest".to_owned(),
            controller_epoch: None,
            expires_at_ms: None,
        }
    }

    #[tokio::test]
    async fn broker_resolves_matching_session_only() {
        let broker = Arc::new(ApprovalBroker::new());
        let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
        let waiter = {
            let broker = Arc::clone(&broker);
            tokio::spawn(async move {
                broker
                    .request_approval(prompt("approval-1"), cancel_rx)
                    .await
            })
        };

        while broker.pending_count() == 0 {
            tokio::task::yield_now().await;
        }
        assert!(!broker.resolve("other-session", "approval-1", 1, ApprovalDecision::Allow));
        assert!(broker.resolve("session-1", "approval-1", 1, ApprovalDecision::Allow));
        assert_eq!(
            waiter.await.expect("审批任务可 join").expect("审批决定"),
            ApprovalDecision::Allow
        );
        assert_eq!(broker.pending_count(), 0);
    }

    #[tokio::test]
    async fn broker_removes_pending_request_when_cancelled() {
        let broker = Arc::new(ApprovalBroker::new());
        let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
        let waiter = {
            let broker = Arc::clone(&broker);
            tokio::spawn(async move {
                broker
                    .request_approval(prompt("approval-2"), cancel_rx)
                    .await
            })
        };
        while broker.pending_count() == 0 {
            tokio::task::yield_now().await;
        }
        cancel_tx.send(true).expect("发送取消信号");
        assert!(waiter.await.expect("审批任务可 join").is_err());
        assert_eq!(broker.pending_count(), 0);
    }

    #[tokio::test]
    async fn broker_binds_controller_epoch_and_expires() {
        let clock = Arc::new(ManualClock::new(1_000));
        let broker = Arc::new(ApprovalBroker::with_clock(clock.clone()));
        let mut bound = prompt("approval-3");
        bound.controller_epoch = Some(7);
        bound.expires_at_ms = Some(2_000);
        let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
        let waiter = {
            let broker = Arc::clone(&broker);
            tokio::spawn(async move { broker.request_approval(bound, cancel_rx).await })
        };
        while broker.pending_count() == 0 {
            tokio::task::yield_now().await;
        }
        assert!(!broker.can_resolve("session-1", "approval-3", 6));
        assert!(!broker.resolve("session-1", "approval-3", 6, ApprovalDecision::Allow));
        assert!(broker.can_resolve("session-1", "approval-3", 7));
        clock.advance_ms(1_000);
        assert!(!broker.can_resolve("session-1", "approval-3", 7));
        _ = cancel_tx.send(true);
        assert!(waiter.await.expect("任务可 join").is_err());

        let mut expiring = prompt("approval-4");
        expiring.expires_at_ms = Some(1_000);
        let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
        let result = broker.request_approval(expiring, cancel_rx).await;
        assert!(matches!(result, Err(super::ApprovalError::Expired)));
    }
}
