//! 会话 Inbox 队列（排队、编辑、取消、重排、steer、立即发送与恢复）的类型化方法。

use oc_protocol::{
    InboxCancelParams, InboxCancelResult, InboxDelivery, InboxEditParams, InboxEditResult,
    InboxEnqueueParams, InboxEnqueueResult, InboxListParams, InboxListResult, InboxReorderParams,
    InboxReorderResult, InboxResumeParams, InboxResumeResult, InboxSendNowParams,
    InboxSendNowResult, InboxSteerParams, InboxSteerResult, MessageAttachment, methods,
};

use crate::client::CoreClient;
use crate::error::ClientError;

impl CoreClient {
    /// 列出 Inbox 队列及暂停状态。
    pub async fn list_inbox(&self, session_id: &str) -> Result<InboxListResult, ClientError> {
        self.call(
            methods::SESSION_INBOX_LIST,
            &InboxListParams {
                session_id: session_id.to_owned(),
            },
        )
        .await
    }

    /// 入队一条用户消息（运行中默认排队）。
    pub async fn enqueue_inbox(
        &self,
        session_id: &str,
        lease_epoch: u64,
        content: String,
        attachments: Vec<MessageAttachment>,
        delivery: InboxDelivery,
        client_request_id: Option<String>,
    ) -> Result<InboxEnqueueResult, ClientError> {
        self.call(
            methods::SESSION_INBOX_ENQUEUE,
            &InboxEnqueueParams {
                session_id: session_id.to_owned(),
                client_id: self.client_id().to_owned(),
                lease_epoch,
                content,
                attachments,
                delivery,
                client_request_id,
            },
        )
        .await
    }

    /// 编辑队列中的一条消息内容。
    pub async fn edit_inbox(
        &self,
        session_id: &str,
        lease_epoch: u64,
        item_id: &str,
        content: String,
        attachments: Option<Vec<MessageAttachment>>,
    ) -> Result<InboxEditResult, ClientError> {
        self.call(
            methods::SESSION_INBOX_EDIT,
            &InboxEditParams {
                session_id: session_id.to_owned(),
                client_id: self.client_id().to_owned(),
                lease_epoch,
                item_id: item_id.to_owned(),
                content,
                attachments,
            },
        )
        .await
    }

    /// 取消队列中的一条消息。
    pub async fn cancel_inbox(
        &self,
        session_id: &str,
        lease_epoch: u64,
        item_id: &str,
    ) -> Result<InboxCancelResult, ClientError> {
        self.call(
            methods::SESSION_INBOX_CANCEL,
            &InboxCancelParams {
                session_id: session_id.to_owned(),
                client_id: self.client_id().to_owned(),
                lease_epoch,
                item_id: item_id.to_owned(),
            },
        )
        .await
    }

    /// 将队列中的消息标记为 steer 引导。
    pub async fn steer_inbox(
        &self,
        session_id: &str,
        lease_epoch: u64,
        item_id: &str,
    ) -> Result<InboxSteerResult, ClientError> {
        self.call(
            methods::SESSION_INBOX_STEER,
            &InboxSteerParams {
                session_id: session_id.to_owned(),
                client_id: self.client_id().to_owned(),
                lease_epoch,
                item_id: item_id.to_owned(),
            },
        )
        .await
    }

    /// 重排队列顺序（必须提交完整的 pending 项顺序）。
    pub async fn reorder_inbox(
        &self,
        session_id: &str,
        lease_epoch: u64,
        item_ids: Vec<String>,
    ) -> Result<InboxReorderResult, ClientError> {
        self.call(
            methods::SESSION_INBOX_REORDER,
            &InboxReorderParams {
                session_id: session_id.to_owned(),
                client_id: self.client_id().to_owned(),
                lease_epoch,
                item_ids,
            },
        )
        .await
    }

    /// 立即发送队列中的一条消息。
    pub async fn send_now_inbox(
        &self,
        session_id: &str,
        lease_epoch: u64,
        item_id: &str,
    ) -> Result<InboxSendNowResult, ClientError> {
        self.call(
            methods::SESSION_INBOX_SEND_NOW,
            &InboxSendNowParams {
                session_id: session_id.to_owned(),
                client_id: self.client_id().to_owned(),
                lease_epoch,
                item_id: Some(item_id.to_owned()),
                content: None,
                attachments: Vec::new(),
                client_request_id: None,
            },
        )
        .await
    }

    /// 恢复被暂停的 Inbox 自动推进。
    pub async fn resume_inbox(
        &self,
        session_id: &str,
        lease_epoch: u64,
    ) -> Result<InboxResumeResult, ClientError> {
        self.call(
            methods::SESSION_INBOX_RESUME,
            &InboxResumeParams {
                session_id: session_id.to_owned(),
                client_id: self.client_id().to_owned(),
                lease_epoch,
            },
        )
        .await
    }
}
