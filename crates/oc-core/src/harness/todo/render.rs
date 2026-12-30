//! 待办清单的模型可读渲染。

use oc_protocol::{TodoItem, TodoStatus};

const TODO_HEADER: &str = "# 当前会话待办\n";
const PENDING_MARK: &str = "[ ]";
const IN_PROGRESS_MARK: &str = "[~]";
const COMPLETED_MARK: &str = "[x]";

/// 把待办渲染为紧凑 Markdown 列表；空清单返回空字符串。
pub fn render_todo_list(items: &[TodoItem]) -> String {
    if items.is_empty() {
        return String::new();
    }
    let mut output = String::from(TODO_HEADER);
    for item in items {
        let mark = match item.status {
            TodoStatus::Pending => PENDING_MARK,
            TodoStatus::InProgress => IN_PROGRESS_MARK,
            TodoStatus::Completed => COMPLETED_MARK,
        };
        output.push_str(&format!("- {mark} {}", item.content));
        if item.status == TodoStatus::InProgress
            && let Some(active_form) = item
                .active_form
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
        {
            output.push_str(&format!("（进行中：{active_form}）"));
        }
        output.push('\n');
    }
    output
}
