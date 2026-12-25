//! Store 会话消息、事件与压缩转发。

use oc_protocol::{
    Compaction, Event, EventKind, ListEventsResult, MessageNode, MessageRole, ToolCallSpec,
};
use serde_json::Value;

use crate::domain::error::StoreError;

use super::facade::Store;

impl Store {
    /// 读取事件页。
    pub async fn list_events(
        &self,
        session_id: &str,
        after_seq: u64,
        limit: u32,
    ) -> Result<ListEventsResult, StoreError> {
        self.repositories
            .events
            .list_events(session_id, after_seq, limit)
            .await
    }

    /// 统计会话数量。
    pub async fn session_count(&self) -> Result<u64, StoreError> {
        self.repositories.sessions.session_count().await
    }

    /// 追加消息。
    pub async fn append_message(
        &self,
        session_id: &str,
        role: MessageRole,
        content: String,
        tool_calls: Vec<ToolCallSpec>,
        tool_call_id: Option<String>,
    ) -> Result<MessageNode, StoreError> {
        self.repositories
            .messages
            .append_message(session_id, role, content, tool_calls, tool_call_id)
            .await
    }

    /// 列出会话消息。
    pub async fn list_messages(&self, session_id: &str) -> Result<Vec<MessageNode>, StoreError> {
        self.repositories.messages.list_messages(session_id).await
    }

    /// 追加事件。
    pub async fn append_event(
        &self,
        session_id: &str,
        kind: EventKind,
        payload: Value,
    ) -> Result<Event, StoreError> {
        self.repositories
            .events
            .append_event(session_id, kind, payload)
            .await
    }

    /// 追加压缩记录。
    pub async fn append_compaction(
        &self,
        session_id: &str,
        compaction: Compaction,
    ) -> Result<(), StoreError> {
        self.repositories
            .compactions
            .append_compaction(session_id, compaction)
            .await
    }

    /// 读取最近一次压缩。
    pub async fn latest_compaction(
        &self,
        session_id: &str,
    ) -> Result<Option<Compaction>, StoreError> {
        self.repositories
            .compactions
            .latest_compaction(session_id)
            .await
    }
}
