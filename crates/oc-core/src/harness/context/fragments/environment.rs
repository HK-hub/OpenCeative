//! 环境上下文片段。

use crate::harness::context::{ContextFragmentProvider, ContextRequest};
use crate::harness::provider::ChatMessage;

const ENVIRONMENT_PRIORITY: i32 = 6;

/// 环境事实片段。
#[derive(Debug, Default)]
pub struct EnvironmentFragment;

impl ContextFragmentProvider for EnvironmentFragment {
    fn name(&self) -> &'static str {
        "environment"
    }

    fn priority(&self) -> i32 {
        ENVIRONMENT_PRIORITY
    }

    fn provide(&self, request: &ContextRequest<'_>) -> Vec<ChatMessage> {
        let Some(environment) = request.environment else {
            return Vec::new();
        };
        vec![ChatMessage::system(environment.render())]
    }
}
