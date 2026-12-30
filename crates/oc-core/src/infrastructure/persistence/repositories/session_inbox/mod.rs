//! SQLite 会话 Inbox 仓储：端口实现入口与子模块命令分发。

mod commands;
mod helpers;
mod lifecycle;
mod state;

use oc_protocol::MessageAttachment;

use crate::domain::error::StoreError;
use crate::domain::repositories::{
    InboxDelivery, InboxEnqueue, InboxEnqueueOutcome, InboxItem, InboxPause, InboxPauseReason,
    RepoFuture, SessionInboxRepository,
};
use crate::infrastructure::persistence::connection::SqliteConn;

pub(super) const PENDING_LIMIT_ERROR: &str = "inbox pending 数量已达上限";

/// SQLite 会话 Inbox 仓储实现。
#[derive(Clone)]
pub struct SqliteSessionInboxRepository {
    pub(super) db: SqliteConn,
}

impl SqliteSessionInboxRepository {
    /// 使用共享数据库连接创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl SessionInboxRepository for SqliteSessionInboxRepository {
    fn enqueue(
        &self,
        request: InboxEnqueue,
    ) -> RepoFuture<'_, Result<InboxEnqueueOutcome, StoreError>> {
        Box::pin(async move { self.enqueue_command(request).await })
    }

    fn list_pending(&self, session_id: &str) -> RepoFuture<'_, Result<Vec<InboxItem>, StoreError>> {
        let session_id = session_id.to_owned();
        Box::pin(async move { self.list_pending_items(&session_id).await })
    }

    fn get(
        &self,
        session_id: &str,
        item_id: &str,
    ) -> RepoFuture<'_, Result<Option<InboxItem>, StoreError>> {
        let session_id = session_id.to_owned();
        let item_id = item_id.to_owned();
        Box::pin(async move { self.get_item(&session_id, &item_id).await })
    }

    fn edit(
        &self,
        session_id: &str,
        item_id: &str,
        content: String,
        attachments: Vec<MessageAttachment>,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<Option<InboxItem>, StoreError>> {
        let session_id = session_id.to_owned();
        let item_id = item_id.to_owned();
        Box::pin(async move {
            self.edit_item(&session_id, &item_id, content, attachments, now_ms)
                .await
        })
    }

    fn cancel(
        &self,
        session_id: &str,
        item_id: &str,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<Option<InboxItem>, StoreError>> {
        let session_id = session_id.to_owned();
        let item_id = item_id.to_owned();
        Box::pin(async move { self.cancel_item(&session_id, &item_id, now_ms).await })
    }

    fn set_delivery(
        &self,
        session_id: &str,
        item_id: &str,
        delivery: InboxDelivery,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<Option<InboxItem>, StoreError>> {
        let session_id = session_id.to_owned();
        let item_id = item_id.to_owned();
        Box::pin(async move {
            self.set_delivery_mode(&session_id, &item_id, delivery, now_ms)
                .await
        })
    }

    fn reorder(
        &self,
        session_id: &str,
        item_ids: &[String],
        now_ms: u64,
    ) -> RepoFuture<'_, Result<Vec<InboxItem>, StoreError>> {
        let session_id = session_id.to_owned();
        let item_ids = item_ids.to_vec();
        Box::pin(async move { self.reorder_items(&session_id, &item_ids, now_ms).await })
    }

    fn send_now_existing(
        &self,
        session_id: &str,
        item_id: &str,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<Option<InboxItem>, StoreError>> {
        let session_id = session_id.to_owned();
        let item_id = item_id.to_owned();
        Box::pin(async move { self.send_now_item(&session_id, &item_id, now_ms).await })
    }

    fn mark_delivered(
        &self,
        session_id: &str,
        item_id: &str,
        message_id: &str,
        turn_id: &str,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<bool, StoreError>> {
        let session_id = session_id.to_owned();
        let item_id = item_id.to_owned();
        let message_id = message_id.to_owned();
        let turn_id = turn_id.to_owned();
        Box::pin(async move {
            self.mark_item_delivered(&session_id, &item_id, &message_id, &turn_id, now_ms)
                .await
        })
    }

    fn list_boundary_steers(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Vec<InboxItem>, StoreError>> {
        let session_id = session_id.to_owned();
        Box::pin(async move { self.boundary_steers(&session_id).await })
    }

    fn select_idle_batch(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Vec<InboxItem>, StoreError>> {
        let session_id = session_id.to_owned();
        Box::pin(async move { self.idle_batch(&session_id).await })
    }

    fn count_pending(&self, session_id: &str) -> RepoFuture<'_, Result<u64, StoreError>> {
        let session_id = session_id.to_owned();
        Box::pin(async move { self.pending_count(&session_id).await })
    }

    fn has_immediate_pending(&self, session_id: &str) -> RepoFuture<'_, Result<bool, StoreError>> {
        let session_id = session_id.to_owned();
        Box::pin(async move { self.has_immediate(&session_id).await })
    }

    fn list_pending_session_ids(&self) -> RepoFuture<'_, Result<Vec<String>, StoreError>> {
        Box::pin(async move { self.pending_session_ids().await })
    }

    fn inbox_state(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Option<InboxPause>, StoreError>> {
        let session_id = session_id.to_owned();
        Box::pin(async move { self.load_inbox_state(&session_id).await })
    }

    fn set_paused(
        &self,
        session_id: &str,
        reason: InboxPauseReason,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<(), StoreError>> {
        let session_id = session_id.to_owned();
        Box::pin(async move { self.pause_state(&session_id, reason, now_ms).await })
    }

    fn clear_paused(
        &self,
        session_id: &str,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<(), StoreError>> {
        let session_id = session_id.to_owned();
        Box::pin(async move { self.clear_pause_state(&session_id, now_ms).await })
    }

    fn prune_terminal(
        &self,
        session_id: &str,
        keep: usize,
    ) -> RepoFuture<'_, Result<(), StoreError>> {
        let session_id = session_id.to_owned();
        Box::pin(async move { self.prune_terminal_items(&session_id, keep).await })
    }
}
