//! 压缩摘要提示词常量与对话转录渲染。

use oc_protocol::{Compaction, MessageNode, MessageRole};

pub(super) const COMPACTION_PROMPT_VERSION: &str = "v2";
pub(super) const COMPACTION_PROMPT_HEADER: &str = "已有摘要（若为空表示首次压缩）：\n";
const COMPACTION_TRANSCRIPT_HEADER: &str = "\n\n需要压缩的更早对话：\n";
const EMPTY_PREVIOUS_SUMMARY: &str = "无";
const ROLE_SYSTEM: &str = "系统";
const ROLE_USER: &str = "用户";
const ROLE_ASSISTANT: &str = "助手";
const ROLE_TOOL: &str = "工具";
const TOOL_CALL_LINE_PREFIX: &str = "  [工具调用] ";
const TOOL_RESULT_PREFIX: &str = "  [工具结果 ";
const TRUNCATE_SUFFIX: &str = "...";
const MAX_TOOL_RESULT_TRANSCRIPT_CHARS: usize = 2_000;
const TOOL_RESULT_PRUNED_SUFFIX: &str = "\n...[工具结果已清理]";

pub(super) fn render_transcript(
    messages: &[MessageNode],
    previous: Option<&Compaction>,
    max_chars: usize,
) -> String {
    let mut transcript = String::new();
    transcript.push_str(COMPACTION_PROMPT_HEADER);
    transcript.push_str(
        previous
            .map(|compaction| compaction.summary.as_str())
            .unwrap_or(EMPTY_PREVIOUS_SUMMARY),
    );
    transcript.push_str(COMPACTION_TRANSCRIPT_HEADER);
    for message in messages {
        push_message(&mut transcript, message);
    }
    truncate_chars(&transcript, max_chars)
}

fn push_message(transcript: &mut String, message: &MessageNode) {
    let role = match message.role {
        MessageRole::System => ROLE_SYSTEM,
        MessageRole::User => ROLE_USER,
        MessageRole::Assistant => ROLE_ASSISTANT,
        MessageRole::Tool => ROLE_TOOL,
    };
    transcript.push_str(role);
    if let Some(tool_call_id) = &message.tool_call_id {
        transcript.push_str(TOOL_RESULT_PREFIX);
        transcript.push_str(tool_call_id);
        transcript.push(']');
    }
    transcript.push('：');
    if message.role == MessageRole::Tool {
        transcript.push_str(&truncate_tool_result(&message.content));
    } else {
        transcript.push_str(&message.content);
    }
    for call in &message.tool_calls {
        transcript.push('\n');
        transcript.push_str(TOOL_CALL_LINE_PREFIX);
        transcript.push_str(&call.id);
        transcript.push(' ');
        transcript.push_str(&call.name);
        transcript.push(' ');
        transcript.push_str(&call.arguments);
    }
    transcript.push('\n');
}

fn truncate_tool_result(content: &str) -> String {
    if content.chars().count() <= MAX_TOOL_RESULT_TRANSCRIPT_CHARS {
        return content.to_owned();
    }
    let mut truncated: String = content
        .chars()
        .take(MAX_TOOL_RESULT_TRANSCRIPT_CHARS)
        .collect();
    truncated.push_str(TOOL_RESULT_PRUNED_SUFFIX);
    truncated
}

fn truncate_chars(value: &str, limit: usize) -> String {
    if value.chars().count() <= limit {
        return value.to_owned();
    }
    let mut truncated: String = value.chars().take(limit).collect();
    truncated.push_str(TRUNCATE_SUFFIX);
    truncated
}
