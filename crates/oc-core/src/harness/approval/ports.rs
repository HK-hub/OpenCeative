//! 审批网关端口。

use std::future::Future;
use std::pin::Pin;

use oc_protocol::ApprovalDecision;
use tokio::sync::watch;

use super::types::{ApprovalError, ApprovalPrompt};

/// Driver/Executor 使用的审批端口。
pub trait ApprovalGateway: Send + Sync {
    /// 请求人工审批，并在决定、取消、过期或通道关闭后返回。
    fn request_approval(
        &self,
        prompt: ApprovalPrompt,
        cancel: watch::Receiver<bool>,
    ) -> Pin<Box<dyn Future<Output = Result<ApprovalDecision, ApprovalError>> + Send + '_>>;
}
