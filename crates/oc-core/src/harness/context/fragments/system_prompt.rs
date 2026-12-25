//! 系统提示片段提供者。

use crate::harness::provider::ChatMessage;

use super::super::ports::ContextFragmentProvider;
use super::super::types::ContextRequest;

const SYSTEM_PROMPT_PRIORITY: i32 = 0;

/// 系统提示片段。
#[derive(Debug, Default)]
pub struct SystemPromptFragment;

impl ContextFragmentProvider for SystemPromptFragment {
    fn name(&self) -> &'static str {
        "system_prompt"
    }

    fn priority(&self) -> i32 {
        SYSTEM_PROMPT_PRIORITY
    }

    fn provide(&self, request: &ContextRequest<'_>) -> Vec<ChatMessage> {
        if request.system_prompt.trim().is_empty() {
            Vec::new()
        } else {
            vec![ChatMessage::system(request.system_prompt)]
        }
    }
}
