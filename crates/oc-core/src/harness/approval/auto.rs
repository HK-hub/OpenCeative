//! 固定结果审批网关，用于确定性测试与受控自动化。

use std::future::Future;
use std::pin::Pin;

use oc_protocol::ApprovalDecision;
use tokio::sync::watch;

use super::ports::ApprovalGateway;
use super::types::{ApprovalError, ApprovalPrompt};
use crate::harness::clock::{Clock, SystemClock};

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
