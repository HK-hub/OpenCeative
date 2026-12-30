//! 会话目标片段：每模型步按当前持久化目标重算，压缩后仍会重新注入。

use crate::harness::context::{ContextFragmentProvider, ContextRequest};
use crate::harness::goal::render_goal_context;
use crate::harness::provider::ChatMessage;

const GOAL_PRIORITY: i32 = 27;

/// 当前会话目标片段（objective 作为不可信任务数据转义）。
#[derive(Debug, Default)]
pub struct GoalFragment;

impl ContextFragmentProvider for GoalFragment {
    fn name(&self) -> &'static str {
        "goal"
    }

    fn priority(&self) -> i32 {
        GOAL_PRIORITY
    }

    fn provide(&self, request: &ContextRequest<'_>) -> Vec<ChatMessage> {
        request
            .goal
            .map(|goal| vec![ChatMessage::system(render_goal_context(goal))])
            .unwrap_or_default()
    }
}
