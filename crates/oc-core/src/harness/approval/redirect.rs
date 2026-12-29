//! 子会话审批冒泡网关：把子代理/teammate 审批归属重定向到父/lead 会话。

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use oc_protocol::ApprovalDecision;
use tokio::sync::watch;

use crate::domain::repositories::Repositories;

use super::ports::ApprovalGateway;
use super::types::{ApprovalError, ApprovalPrompt, ApprovalScope};

/// 将指定子会话的审批请求重定向到父会话的人类审批通道。
///
/// 不改变工具参数摘要、调用序号或过期时间，只改写会话归属与 controller epoch。
pub struct SessionApprovalProxy {
    inner: Arc<dyn ApprovalGateway>,
    repositories: Repositories,
    parent_session_id: String,
    child_session_id: String,
    origin_label: String,
}

impl SessionApprovalProxy {
    /// 为指定子会话创建审批冒泡代理。
    pub fn new(
        inner: Arc<dyn ApprovalGateway>,
        repositories: Repositories,
        parent_session_id: String,
        child_session_id: String,
        origin_label: String,
    ) -> Self {
        Self {
            inner,
            repositories,
            parent_session_id,
            child_session_id,
            origin_label,
        }
    }
}

impl ApprovalGateway for SessionApprovalProxy {
    fn approval_scope(&self, session_id: &str) -> Option<ApprovalScope> {
        (session_id == self.child_session_id).then(|| ApprovalScope {
            session_id: self.parent_session_id.clone(),
            origin_label: Some(self.origin_label.clone()),
        })
    }

    fn request_approval(
        &self,
        mut prompt: ApprovalPrompt,
        cancel: watch::Receiver<bool>,
    ) -> Pin<Box<dyn Future<Output = Result<ApprovalDecision, ApprovalError>> + Send + '_>> {
        let inner = Arc::clone(&self.inner);
        let repositories = self.repositories.clone();
        let parent_session_id = self.parent_session_id.clone();
        let child_session_id = self.child_session_id.clone();
        Box::pin(async move {
            if prompt.session_id != child_session_id {
                return inner.request_approval(prompt, cancel).await;
            }
            let parent = repositories
                .sessions
                .get_session(&parent_session_id)
                .await
                .map_err(|_| ApprovalError::Closed)?
                .ok_or(ApprovalError::Closed)?;
            prompt.session_id = parent_session_id;
            prompt.controller_epoch = parent.controller.map(|controller| controller.lease_epoch);
            inner.request_approval(prompt, cancel).await
        })
    }
}
