//! 默认上下文片段：系统提示、压缩摘要与对话历史。

mod compaction_summary;
mod conversation;
mod system_prompt;

pub use compaction_summary::CompactionSummaryFragment;
pub use conversation::ConversationFragment;
pub use system_prompt::SystemPromptFragment;
