//! 工具审批端口与交互式审批代理。
//!
//! Driver 只依赖 [`ApprovalGateway`] trait；通过 RPC 运行时使用 [`ApprovalBroker`]，
//! 由任一持有有效 controller 租约的连接调用 `approval.respond` 完成审批。

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;

use oc_protocol::{ApprovalDecision, ApprovalRisk};
use tokio::sync::{oneshot, watch};

/// 发送给审批网关的提示信息。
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
}

/// 审批网关错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ApprovalError {
    /// 等待审批期间运行被取消。
    #[error("审批等待已取消")]
    Cancelled,
    /// 审批通道已关闭或请求过期。
    #[error("审批请求已关闭或过期")]
    Closed,
}

/// Driver 使用的审批端口。
pub trait ApprovalGateway: Send + Sync {
    /// 请求人工审批，并在决定、取消或通道关闭后返回。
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
        _prompt: ApprovalPrompt,
        cancel: watch::Receiver<bool>,
    ) -> Pin<Box<dyn Future<Output = Result<ApprovalDecision, ApprovalError>> + Send + '_>> {
        let decision = self.decision;
        Box::pin(async move {
            if *cancel.borrow() {
                return Err(ApprovalError::Cancelled);
            }
            Ok(decision)
        })
    }
}

struct PendingApproval {
    session_id: String,
    reply: oneshot::Sender<ApprovalDecision>,
}

/// 跨连接共享的审批代理；`approval.respond` 通过它唤醒等待中的 Driver。
#[derive(Default)]
pub struct ApprovalBroker {
    pending: Mutex<HashMap<String, PendingApproval>>,
}

impl ApprovalBroker {
    /// 创建空审批代理。
    pub fn new() -> Self {
        Self::default()
    }

    /// 解决一条待审批请求；会话不匹配或已过期时返回 `false`。
    pub fn resolve(&self, session_id: &str, approval_id: &str, decision: ApprovalDecision) -> bool {
        let mut pending = self
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let matches = pending
            .get(approval_id)
            .is_some_and(|entry| entry.session_id == session_id);
        if !matches {
            return false;
        }
        match pending.remove(approval_id) {
            Some(entry) => entry.reply.send(decision).is_ok(),
            None => false,
        }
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
            let approval_id = prompt.id.clone();
            let (reply_tx, reply_rx) = oneshot::channel();
            self.pending
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(
                    approval_id.clone(),
                    PendingApproval {
                        session_id: prompt.session_id,
                        reply: reply_tx,
                    },
                );

            let mut cancel = cancel;
            tokio::select! {
                decision = reply_rx => decision.map_err(|_| ApprovalError::Closed),
                _ = cancel.changed() => {
                    self.pending
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .remove(&approval_id);
                    Err(ApprovalError::Cancelled)
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use oc_protocol::{ApprovalDecision, ApprovalRisk};

    use super::{ApprovalBroker, ApprovalGateway, ApprovalPrompt};

    fn prompt(id: &str) -> ApprovalPrompt {
        ApprovalPrompt {
            id: id.to_owned(),
            session_id: "session-1".to_owned(),
            run_id: "run-1".to_owned(),
            tool_call_id: "call-1".to_owned(),
            tool_name: "write_file".to_owned(),
            risk: ApprovalRisk::Medium,
            summary: "写入文件".to_owned(),
        }
    }

    #[tokio::test]
    async fn broker_resolves_matching_session_only() {
        let broker = std::sync::Arc::new(ApprovalBroker::new());
        let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
        let waiter = {
            let broker = std::sync::Arc::clone(&broker);
            tokio::spawn(async move {
                broker
                    .request_approval(prompt("approval-1"), cancel_rx)
                    .await
            })
        };

        while broker.pending_count() == 0 {
            tokio::task::yield_now().await;
        }
        assert!(!broker.resolve("other-session", "approval-1", ApprovalDecision::Allow));
        assert!(broker.resolve("session-1", "approval-1", ApprovalDecision::Allow));
        assert_eq!(
            waiter.await.expect("审批任务可 join").expect("审批决定"),
            ApprovalDecision::Allow
        );
        assert_eq!(broker.pending_count(), 0);
    }

    #[tokio::test]
    async fn broker_removes_pending_request_when_cancelled() {
        let broker = std::sync::Arc::new(ApprovalBroker::new());
        let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
        let waiter = {
            let broker = std::sync::Arc::clone(&broker);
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
}
