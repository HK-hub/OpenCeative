//! 后台异步压缩任务句柄：在模型请求期间并发生成摘要，在下一模型步/溢出恢复/回合结束汇合。

use std::time::Instant;

use tokio::task::JoinHandle;

use crate::harness::compaction::{CompactionError, CompactionOutcome, CompactionReason};

/// 在途的后台压缩任务；未被汇合而随 `LoopState` 丢弃时中止任务。
pub(in crate::harness::driver) struct BackgroundCompaction {
    pub(super) reason: CompactionReason,
    pub(super) model: String,
    pub(super) started_at: Instant,
    pub(super) handle: Option<JoinHandle<Result<Option<CompactionOutcome>, CompactionError>>>,
}

impl Drop for BackgroundCompaction {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            handle.abort();
        }
    }
}
