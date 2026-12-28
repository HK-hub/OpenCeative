//! 记忆上下文片段：把已召回的长期记忆注入模型上下文。

use crate::harness::provider::ChatMessage;

use super::render::render_memory;
use crate::harness::context::{ContextFragmentProvider, ContextRequest};

const MEMORY_PRIORITY: i32 = 25;

/// 长期记忆片段；位于压缩摘要之后、对话历史之前。
#[derive(Debug, Default)]
pub struct MemoryFragment;

impl ContextFragmentProvider for MemoryFragment {
    fn name(&self) -> &'static str {
        "memory"
    }

    fn priority(&self) -> i32 {
        MEMORY_PRIORITY
    }

    fn provide(&self, request: &ContextRequest<'_>) -> Vec<ChatMessage> {
        if request.memory.is_empty() {
            return Vec::new();
        }
        vec![ChatMessage::system(render_memory(request.memory))]
    }
}
