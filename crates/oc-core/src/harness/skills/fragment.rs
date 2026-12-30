//! 技能索引片段：把可用技能的名称与描述注入系统提示之后。

use crate::harness::context::{ContextFragmentProvider, ContextRequest};
use crate::harness::provider::ChatMessage;

use super::render::render_skill_index;

const SKILL_PRIORITY: i32 = 15;

/// 技能索引片段。
#[derive(Debug, Default)]
pub struct SkillIndexFragment;

impl ContextFragmentProvider for SkillIndexFragment {
    fn name(&self) -> &'static str {
        "skills"
    }

    fn priority(&self) -> i32 {
        SKILL_PRIORITY
    }

    fn provide(&self, request: &ContextRequest<'_>) -> Vec<ChatMessage> {
        if request.skills.is_empty() {
            return Vec::new();
        }
        vec![ChatMessage::system(render_skill_index(
            request.skills,
            request.omitted_skills,
        ))]
    }
}
