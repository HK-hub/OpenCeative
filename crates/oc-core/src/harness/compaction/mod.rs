//! 上下文压缩端口、切点算法、摘要生成与默认压缩引擎。
//!
//! 压缩只追加 `Compaction` 记录与 `ContextCompacted` 事件（由仓储在同一
//! 事务内写入），不修改原始消息；切点选择、摘要生成与 Token 估算均可替换，
//! 并且不会切断工具调用与工具结果对。

mod cut_point;
mod engine;
mod summary;
mod transcript;
mod trigger;
mod types;

pub use cut_point::{CutPointSelector, RecentTokenCutPointSelector};
pub use engine::{CompactionEngineDeps, DefaultCompactionEngine};
pub use summary::{ProviderSummaryGenerator, SummaryGenerator, SummaryInput, SummaryOutput};
pub use trigger::{
    CompactionReason, CompactionSignal, CompactionTrigger, DisabledCompactionTrigger,
    ThresholdCompactionTrigger, build_compaction_trigger,
};
pub use types::{
    CompactionEngine, CompactionError, CompactionFuture, CompactionOutcome, CompactionPolicy,
    CompactionRequest,
};
