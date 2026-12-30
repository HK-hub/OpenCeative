//! Inbox 服务与调度器端口。

use std::future::Future;
use std::pin::Pin;

use oc_protocol::{
    InboxCancelParams, InboxCancelResult, InboxEditParams, InboxEditResult, InboxEnqueueParams,
    InboxEnqueueResult, InboxListResult, InboxReorderParams, InboxReorderResult, InboxResumeParams,
    InboxResumeResult, InboxSendNowParams, InboxSendNowResult, InboxSteerParams, InboxSteerResult,
};

use super::error::InboxError;

/// Inbox 异步结果类型。
pub type InboxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 会话 Inbox 应用服务端口。
pub trait InboxService: Send + Sync {
    /// 列出 pending 消息与暂停状态。
    fn list(&self, session_id: &str) -> InboxFuture<'_, Result<InboxListResult, InboxError>>;
    /// 入队一条消息并唤醒队列。
    fn enqueue(
        &self,
        params: InboxEnqueueParams,
    ) -> InboxFuture<'_, Result<InboxEnqueueResult, InboxError>>;
    /// 编辑 pending 消息。
    fn edit(&self, params: InboxEditParams)
    -> InboxFuture<'_, Result<InboxEditResult, InboxError>>;
    /// 取消 pending 消息（已取消幂等）。
    fn cancel(
        &self,
        params: InboxCancelParams,
    ) -> InboxFuture<'_, Result<InboxCancelResult, InboxError>>;
    /// 将 pending 消息切换为 Steer。
    fn steer(
        &self,
        params: InboxSteerParams,
    ) -> InboxFuture<'_, Result<InboxSteerResult, InboxError>>;
    /// 重排全部 pending 消息。
    fn reorder(
        &self,
        params: InboxReorderParams,
    ) -> InboxFuture<'_, Result<InboxReorderResult, InboxError>>;
    /// 立即发送既有或新消息。
    fn send_now(
        &self,
        params: InboxSendNowParams,
    ) -> InboxFuture<'_, Result<InboxSendNowResult, InboxError>>;
    /// 清除暂停并唤醒队列。
    fn resume(
        &self,
        params: InboxResumeParams,
    ) -> InboxFuture<'_, Result<InboxResumeResult, InboxError>>;
    /// controller claim 成功后按配置唤醒队列。
    fn on_controller_claimed(&self, session_id: &str) -> InboxFuture<'_, Result<(), InboxError>>;
    /// 空闲会话收到用户 Stop 时暂停自动推进（存在 pending 且无 Immediate）。
    fn pause_after_user_stop(&self, session_id: &str) -> InboxFuture<'_, Result<(), InboxError>>;
}

/// 会话 Inbox 调度器端口；`wake` 必须合并重复唤醒且不阻塞调用方。
pub trait SessionInboxDispatcher: Send + Sync {
    /// 请求尽快评估并推进指定会话。
    fn wake(&self, session_id: &str);
}
