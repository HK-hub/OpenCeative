//! 会话待办片段：每步重算，压缩后仍会重新注入当前清单。

use crate::harness::context::{ContextFragmentProvider, ContextRequest};
use crate::harness::provider::ChatMessage;
use crate::harness::todo::render_todo_list;

const TODO_PRIORITY: i32 = 26;

/// 当前会话待办片段。
#[derive(Debug, Default)]
pub struct TodoFragment;

impl ContextFragmentProvider for TodoFragment {
    fn name(&self) -> &'static str {
        "todo"
    }

    fn priority(&self) -> i32 {
        TODO_PRIORITY
    }

    fn provide(&self, request: &ContextRequest<'_>) -> Vec<ChatMessage> {
        let rendered = render_todo_list(request.todos);
        if rendered.is_empty() {
            Vec::new()
        } else {
            vec![ChatMessage::system(rendered)]
        }
    }
}
