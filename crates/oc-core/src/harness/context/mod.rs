//! 上下文组装组件：Fragment Provider、Token 估算与投影。
//!
//! Driver 不再自行拼接系统提示、摘要与对话；所有上下文片段都通过
//! [`ContextFragmentProvider`] 按优先级组装，Token 估算通过
//! [`TokenEstimator`] 注入，便于替换精确 tokenizer。

mod assembler;
mod budget;
mod environment;
mod fragments;
mod index;
mod instructions;
mod ports;
mod prompt_cache;
mod prune;
mod tiktoken;
mod types;

pub use assembler::DefaultContextAssembler;
pub use budget::{
    ContextBudgetInput, ContextBudgetPlan, ContextBudgetPlanner, DefaultContextBudgetPlanner,
};
pub use environment::{
    EnvironmentContext, EnvironmentContextProvider, SystemEnvironmentContextProvider,
};
pub use fragments::{
    CompactionSummaryFragment, ConversationFragment, EnvironmentFragment, GoalFragment,
    ProjectInstructionsFragment, SystemPromptFragment, TodoFragment,
};
pub(crate) use index::compaction_start_index;
pub use instructions::{
    FileProjectInstructionsLoader, InstructionDocument, ProjectInstructions,
    ProjectInstructionsLoader,
};
pub use ports::{ContextAssembler, ContextFragmentProvider, TokenEstimator};
pub use prompt_cache::{
    DefaultPromptCacheStrategy, DisabledPromptCacheStrategy, PromptCacheRequest,
    PromptCacheStrategy, build_prompt_cache_strategy,
};
pub use prune::prune_tool_results;
pub use tiktoken::TiktokenTokenEstimator;
pub use types::{ContextProjection, ContextRequest};
