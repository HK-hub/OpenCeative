//! 上下文组装组件：Fragment Provider、Token 估算与投影。
//!
//! Driver 不再自行拼接系统提示、摘要与对话；所有上下文片段都通过
//! [`ContextFragmentProvider`] 按优先级组装，Token 估算通过
//! [`TokenEstimator`] 注入，便于替换精确 tokenizer。

mod assembler;
mod estimator;
mod fragments;
mod index;
mod ports;
mod types;

pub use assembler::DefaultContextAssembler;
pub use estimator::ApproxTokenEstimator;
pub use fragments::{CompactionSummaryFragment, ConversationFragment, SystemPromptFragment};
pub(crate) use index::compaction_start_index;
pub use ports::{ContextAssembler, ContextFragmentProvider, TokenEstimator};
pub use types::{ContextProjection, ContextRequest};
