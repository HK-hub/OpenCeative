//! 项目指令片段：把向上发现的项目约定注入系统上下文。

use crate::harness::context::{ContextFragmentProvider, ContextRequest};
use crate::harness::provider::ChatMessage;

const PROJECT_INSTRUCTIONS_PRIORITY: i32 = 5;

/// 项目指令片段。
#[derive(Debug, Default)]
pub struct ProjectInstructionsFragment;

impl ContextFragmentProvider for ProjectInstructionsFragment {
    fn name(&self) -> &'static str {
        "project_instructions"
    }

    fn priority(&self) -> i32 {
        PROJECT_INSTRUCTIONS_PRIORITY
    }

    fn provide(&self, request: &ContextRequest<'_>) -> Vec<ChatMessage> {
        let Some(instructions) = request.project_instructions else {
            return Vec::new();
        };
        if instructions.is_empty() {
            return Vec::new();
        }
        vec![ChatMessage::system(instructions.render())]
    }
}
