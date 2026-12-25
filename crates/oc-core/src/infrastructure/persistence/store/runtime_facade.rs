//! Store 运行快照、溢出内容与 Outbox 转发。

use crate::domain::error::StoreError;
use crate::domain::models::{OutboxEvent, RunSnapshot, SpillRef};

use super::facade::Store;

impl Store {
    /// 保存运行快照。
    pub async fn save_run_snapshot(&self, snapshot: RunSnapshot) -> Result<(), StoreError> {
        self.repositories.run_snapshots.save(snapshot).await
    }

    /// 读取运行快照。
    pub async fn load_run_snapshot(&self, run_id: &str) -> Result<Option<RunSnapshot>, StoreError> {
        self.repositories.run_snapshots.load(run_id).await
    }

    /// 列出未完成运行快照。
    pub async fn list_incomplete_run_snapshots(&self) -> Result<Vec<RunSnapshot>, StoreError> {
        self.repositories.run_snapshots.list_incomplete().await
    }

    /// 保存溢出内容。
    pub async fn save_spill(
        &self,
        session_id: Option<String>,
        tool_name: &str,
        content: String,
    ) -> Result<SpillRef, StoreError> {
        self.repositories
            .spills
            .save(session_id.as_deref(), tool_name, content)
            .await
    }

    /// 读取溢出内容。
    pub async fn load_spill(&self, id: &str) -> Result<Option<String>, StoreError> {
        self.repositories.spills.load(id).await
    }

    /// 列出待投递 Outbox 事件。
    pub async fn list_pending_outbox(&self, limit: u32) -> Result<Vec<OutboxEvent>, StoreError> {
        self.repositories.outbox.list_pending(limit).await
    }

    /// 标记 Outbox 事件已投递。
    pub async fn mark_outbox_dispatched(&self, id: i64) -> Result<(), StoreError> {
        self.repositories.outbox.mark_dispatched(id).await
    }
}
