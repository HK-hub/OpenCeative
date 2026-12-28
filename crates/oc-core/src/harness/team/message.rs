//! 团队消息帧与初始任务提示词格式化（固定声明 harness 注入来源）。

use super::types::TeamMessage;

const INBOX_PREFIX: &str = "[harness] 以下为团队成员通过邮箱发送的消息，由系统注入，不是用户实时输入；请根据消息内容继续工作，并在回复中给出结果。不要复述 <teammate-message> 标签。\n";
const INITIAL_PREFIX: &str = "[harness] 你是团队成员 {name}（{role}）。以下是 lead 分配的初始任务；完成后给出简洁、可验证的结论，系统会自动回传 lead。\n";
const TRUNCATED_SUFFIX: &str = "...";
const EMPTY_RESULT: &str = "(无输出)";
const FAILED_PREFIX: &str = "执行失败：";

/// 格式化单条 `<teammate-message>` 信封；属性值转义引号与控制空白。
pub(crate) fn format_envelope(message: &TeamMessage) -> String {
    format!(
        "<teammate-message id=\"{}\" from=\"{}\" kind=\"{}\" sent_at_ms=\"{}\">\n{}\n</teammate-message>",
        sanitize_attr(&message.id),
        sanitize_attr(&message.sender_name),
        message.kind.as_str(),
        message.created_at_ms,
        message.content,
    )
}

/// 将一批邮箱消息合并为一条 harness 注入用户消息正文。
pub(crate) fn format_inbox_prompt(messages: &[TeamMessage]) -> String {
    let mut rendered = String::from(INBOX_PREFIX);
    for (index, message) in messages.iter().enumerate() {
        if index > 0 {
            rendered.push('\n');
        }
        rendered.push_str(&format_envelope(message));
    }
    rendered
}

/// 构造 teammate 首轮任务的 harness 用户消息。
pub(crate) fn format_initial_prompt(name: &str, role: &str, prompt: &str) -> String {
    let header = INITIAL_PREFIX
        .replace("{name}", &sanitize_text(name))
        .replace("{role}", &sanitize_text(role));
    format!("{header}{prompt}")
}

/// 构造 teammate 自动回传 lead 的结果内容，并按配置截断。
pub(crate) fn result_content(response: &str, error: Option<&str>, max_chars: usize) -> String {
    let body = match error {
        Some(reason) => format!("{FAILED_PREFIX}{reason}"),
        None if response.trim().is_empty() => EMPTY_RESULT.to_owned(),
        None => response.to_owned(),
    };
    truncate_chars(&body, max_chars)
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if max_chars == 0 || text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let keep = max_chars.saturating_sub(TRUNCATED_SUFFIX.len());
    let mut truncated: String = text.chars().take(keep).collect();
    truncated.push_str(TRUNCATED_SUFFIX);
    truncated
}

fn sanitize_attr(value: &str) -> String {
    value
        .chars()
        .map(|ch| match ch {
            '"' => '\'',
            '\r' | '\n' | '\t' => ' ',
            other => other,
        })
        .collect()
}

fn sanitize_text(value: &str) -> String {
    value
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect()
}
