//! teammate 审批冒泡网关：把队友工具审批归属到 lead 会话的人类审批通道。

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use tokio::sync::watch;

use crate::domain::repositories::Repositories;
use crate::harness::approval::{ApprovalError, ApprovalGateway, ApprovalPrompt, ApprovalScope};
use oc_protocol::ApprovalDecision;

/// 将 teammate 审批请求重定向到 lead 会话的网关装饰器。
///
/// 只改写审批归属与 controller epoch，不改变工具参数摘要、调用序号或过期时间；
/// 审批决定仍由 lead 会话的 controller 经现有 `ApprovalBroker`/RPC 解析。
pub(crate) struct TeamApprovalGateway {
    inner: Arc<dyn ApprovalGateway>,
    repositories: Repositories,
    lead_session_id: String,
    teammate_session_id: String,
    teammate_name: String,
}

impl TeamApprovalGateway {
    /// 为一个 teammate 循环创建审批冒泡网关。
    pub(crate) fn new(
        inner: Arc<dyn ApprovalGateway>,
        repositories: Repositories,
        lead_session_id: String,
        teammate_session_id: String,
        teammate_name: String,
    ) -> Self {
        Self {
            inner,
            repositories,
            lead_session_id,
            teammate_session_id,
            teammate_name,
        }
    }

    fn is_bubbled_session(&self, session_id: &str) -> bool {
        session_id == self.teammate_session_id || session_id == self.lead_session_id
    }
}

impl ApprovalGateway for TeamApprovalGateway {
    fn approval_scope(&self, session_id: &str) -> Option<ApprovalScope> {
        (session_id == self.teammate_session_id).then(|| ApprovalScope {
            session_id: self.lead_session_id.clone(),
            origin_label: Some(self.teammate_name.clone()),
        })
    }

    fn request_approval(
        &self,
        mut prompt: ApprovalPrompt,
        cancel: watch::Receiver<bool>,
    ) -> Pin<Box<dyn Future<Output = Result<ApprovalDecision, ApprovalError>> + Send + '_>> {
        let inner = Arc::clone(&self.inner);
        let repositories = self.repositories.clone();
        let lead_session_id = self.lead_session_id.clone();
        let teammate_session_id = self.teammate_session_id.clone();
        let bubble = self.is_bubbled_session(&prompt.session_id);
        Box::pin(async move {
            if !bubble {
                return inner.request_approval(prompt, cancel).await;
            }
            let lead = repositories
                .sessions
                .get_session(&lead_session_id)
                .await
                .map_err(|_| ApprovalError::Closed)?
                .ok_or(ApprovalError::Closed)?;
            if prompt.session_id == teammate_session_id {
                prompt.session_id = lead_session_id;
            }
            // 使用 lead 当前 controller epoch，避免 teammate 继承的旧 epoch
            // 在 lead 重新认领 controller 后导致待审批请求无法解析。
            prompt.controller_epoch = lead.controller.map(|controller| controller.lease_epoch);
            inner.request_approval(prompt, cancel).await
        })
    }
}
