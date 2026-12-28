//! 审批网关端口。

use std::future::Future;
use std::pin::Pin;

use oc_protocol::ApprovalDecision;
use tokio::sync::watch;

use super::types::{ApprovalError, ApprovalPrompt, ApprovalScope};

/// Driver/Executor 使用的审批端口。
pub trait ApprovalGateway: Send + Sync {
    /// 返回某会话审批请求的归属范围；默认 `None` 表示留在原会话。
    ///
    /// 组合根为 teammate 注入冒泡网关时，返回 lead 会话与来源标签，
    /// 使工具执行器把审批记录/事件写到 lead 会话并由 lead controller 解析。
    fn approval_scope(&self, session_id: &str) -> Option<ApprovalScope> {
        let _ = session_id;
        None
    }

    /// 请求人工审批，并在决定、取消、过期或通道关闭后返回。
    fn request_approval(
        &self,
        prompt: ApprovalPrompt,
        cancel: watch::Receiver<bool>,
    ) -> Pin<Box<dyn Future<Output = Result<ApprovalDecision, ApprovalError>> + Send + '_>>;
}
