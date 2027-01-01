//! 无人值守 turn 的审批网关装饰器（Cron）：按配置拒绝/允许/沿用底层网关。

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use oc_protocol::ApprovalDecision;
use tokio::sync::watch;

use crate::harness::cron::UnattendedApproval;

use super::{ApprovalError, ApprovalGateway, ApprovalPrompt, ApprovalScope};

/// 无人值守审批网关：`Deny`/`Allow` 直接返回固定决策，`Inherit` 转发底层网关。
pub struct UnattendedApprovalGateway {
    inner: Arc<dyn ApprovalGateway>,
    policy: UnattendedApproval,
}

impl UnattendedApprovalGateway {
    /// 以底层网关与无人值守策略构造。
    pub fn new(inner: Arc<dyn ApprovalGateway>, policy: UnattendedApproval) -> Self {
        Self { inner, policy }
    }
}

impl ApprovalGateway for UnattendedApprovalGateway {
    fn approval_scope(&self, session_id: &str) -> Option<ApprovalScope> {
        match self.policy {
            UnattendedApproval::Inherit => self.inner.approval_scope(session_id),
            UnattendedApproval::Deny | UnattendedApproval::Allow => None,
        }
    }

    fn request_approval(
        &self,
        prompt: ApprovalPrompt,
        cancel: watch::Receiver<bool>,
    ) -> Pin<Box<dyn Future<Output = Result<ApprovalDecision, ApprovalError>> + Send + '_>> {
        match self.policy {
            UnattendedApproval::Inherit => self.inner.request_approval(prompt, cancel),
            UnattendedApproval::Deny => Box::pin(async move {
                let _ = (prompt, cancel);
                Ok(ApprovalDecision::Deny)
            }),
            UnattendedApproval::Allow => Box::pin(async move {
                let _ = (prompt, cancel);
                Ok(ApprovalDecision::Allow)
            }),
        }
    }
}
