//! 默认上下文片段：系统提示、压缩摘要与对话历史。

mod compaction_summary;
mod conversation;
mod environment;
mod goal;
mod project_instructions;
mod system_prompt;
mod todo;

pub use compaction_summary::CompactionSummaryFragment;
pub use conversation::ConversationFragment;
pub use environment::EnvironmentFragment;
pub use goal::GoalFragment;
pub use project_instructions::ProjectInstructionsFragment;
pub use system_prompt::SystemPromptFragment;
pub use todo::TodoFragment;
