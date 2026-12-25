//! 会话上下文估算、投影与追加式压缩。
//!
//! 压缩只追加一条 `Compaction` 记录和 `ContextCompacted` 事件，不修改原始消息。
//! 构造模型上下文时使用最新摘要替换被压缩的旧消息段，并保留摘要之后的原始尾部。

use oc_protocol::{Compaction, MessageNode, MessageRole};
use serde_json::Value;
use tokio::sync::watch;

use crate::harness::driver::HarnessError;
use crate::harness::provider::{
    ChatMessage, ChatProvider, ChatRequest, ProviderError, ProviderToolCall, ToolDefinition,
};
use crate::harness::settings::HarnessSettings;
use crate::store::Store;

const CHARS_PER_TOKEN_ESTIMATE: u64 = 2;
const MESSAGE_OVERHEAD_TOKENS: u64 = 4;
const SUMMARY_OVERHEAD_TOKENS: u64 = 8;
const TRUNCATE_SUFFIX: &str = "...";
const COMPACTION_CONTEXT_PREFIX: &str =
    "以下是对更早会话的压缩摘要，请将其视为已确认的历史上下文：\n";
const COMPACTION_SYSTEM_PROMPT: &str = "你是会话上下文压缩器。请将较早的对话与工具结果压缩为准确、可继续工作的中文摘要，保留用户目标、已确认决策、修改过的文件、关键命令结果、未解决问题与下一步。不要编造未发生的事实。";
const COMPACTION_PROMPT_HEADER: &str = "已有摘要（若为空表示首次压缩）：\n";
const COMPACTION_TRANSCRIPT_HEADER: &str = "\n\n需要压缩的更早对话：\n";
const COMPACTION_INSTRUCTIONS_HEADER: &str = "\n\n额外压缩指引：\n";
const EMPTY_PREVIOUS_SUMMARY: &str = "无";
const NO_EXTRA_INSTRUCTIONS: &str = "无";
const EMPTY_SUMMARY_ERROR: &str = "压缩模型返回了空摘要";
const ROLE_SYSTEM: &str = "系统";
const ROLE_USER: &str = "用户";
const ROLE_ASSISTANT: &str = "助手";
const ROLE_TOOL: &str = "工具";
const TOOL_CALL_LINE_PREFIX: &str = "  [工具调用] ";
const TOOL_RESULT_PREFIX: &str = "  [工具结果 ";

mod snapshot_keys {
    pub(super) const SYSTEM_PROMPT: &str = "system_prompt";
    pub(super) const MODEL: &str = "model";
}

/// 将文本粗略估算为 token 数；中英文混合场景采用保守的 2 字符/token 近似。
pub fn estimate_tokens(text: &str) -> u64 {
    let chars = u64::try_from(text.chars().count()).unwrap_or(u64::MAX);
    chars.div_ceil(CHARS_PER_TOKEN_ESTIMATE)
}

fn estimate_message_tokens(message: &MessageNode) -> u64 {
    let mut tokens = estimate_tokens(&message.content).saturating_add(MESSAGE_OVERHEAD_TOKENS);
    for call in &message.tool_calls {
        tokens = tokens
            .saturating_add(estimate_tokens(&call.id))
            .saturating_add(estimate_tokens(&call.name))
            .saturating_add(estimate_tokens(&call.arguments));
    }
    tokens
}

/// 估算当前模型可见上下文的 token 数量（含系统提示、摘要与工具声明）。
pub fn estimate_context_tokens(
    system_prompt: &str,
    messages: &[MessageNode],
    compaction: Option<&Compaction>,
    tools: &[ToolDefinition],
) -> u64 {
    let mut tokens = estimate_tokens(system_prompt);
    let start_index = compaction_start_index(messages, compaction);
    if let Some(compaction) = compaction {
        tokens = tokens
            .saturating_add(estimate_tokens(&compaction.summary))
            .saturating_add(SUMMARY_OVERHEAD_TOKENS);
    }
    for message in &messages[start_index..] {
        tokens = tokens.saturating_add(estimate_message_tokens(message));
    }
    for tool in tools {
        let schema = serde_json::to_string(tool).unwrap_or_default();
        tokens = tokens.saturating_add(estimate_tokens(&schema));
    }
    tokens
}

/// 判断当前上下文是否已超过自动压缩阈值。
pub fn needs_compaction(
    settings: &HarnessSettings,
    messages: &[MessageNode],
    compaction: Option<&Compaction>,
    tools: &[ToolDefinition],
) -> bool {
    settings.auto_compact
        && estimate_context_tokens(&settings.system_prompt, messages, compaction, tools)
            >= settings.effective_context_limit()
}

fn compaction_start_index(messages: &[MessageNode], compaction: Option<&Compaction>) -> usize {
    let Some(compaction) = compaction else {
        return 0;
    };
    let Some(first_kept_id) = compaction.first_kept_message_id.as_deref() else {
        return messages.len();
    };
    messages
        .iter()
        .position(|message| message.id == first_kept_id)
        .unwrap_or(0)
}

/// 按最新压缩记录把原始消息投影成 Provider 可接受的消息列表。
pub fn build_chat_messages(
    system_prompt: &str,
    messages: &[MessageNode],
    compaction: Option<&Compaction>,
) -> Vec<ChatMessage> {
    let mut projected = Vec::with_capacity(messages.len() + 2);
    projected.push(ChatMessage::system(system_prompt));
    if let Some(compaction) = compaction {
        projected.push(ChatMessage::system(format!(
            "{COMPACTION_CONTEXT_PREFIX}{}",
            compaction.summary
        )));
    }
    let start_index = compaction_start_index(messages, compaction);
    for node in &messages[start_index..] {
        match node.role {
            MessageRole::System => {}
            MessageRole::User => projected.push(ChatMessage::user(node.content.clone())),
            MessageRole::Assistant => {
                let content = if node.content.is_empty() {
                    None
                } else {
                    Some(node.content.clone())
                };
                let tool_calls = node
                    .tool_calls
                    .iter()
                    .map(|call| ProviderToolCall {
                        id: call.id.clone(),
                        name: call.name.clone(),
                        arguments: call.arguments.clone(),
                    })
                    .collect();
                projected.push(ChatMessage::assistant(content, tool_calls));
            }
            MessageRole::Tool => projected.push(ChatMessage::tool(
                node.tool_call_id.clone().unwrap_or_default(),
                node.content.clone(),
            )),
        }
    }
    projected
}

fn choose_cut_index(messages: &[MessageNode], keep_recent_tokens: u64) -> usize {
    let mut kept_tokens = 0u64;
    let mut cut_index = messages.len();
    for (index, message) in messages.iter().enumerate().rev() {
        let tokens = estimate_message_tokens(message);
        if kept_tokens > 0 && kept_tokens.saturating_add(tokens) > keep_recent_tokens {
            break;
        }
        kept_tokens = kept_tokens.saturating_add(tokens);
        cut_index = index;
    }
    // 若最近预算足以覆盖全部消息，手动压缩仍保留最后一条并摘要更早内容。
    if cut_index == 0 {
        cut_index = messages.len().saturating_sub(1);
    }
    cut_index
}

fn render_transcript(messages: &[MessageNode]) -> String {
    let mut rendered = String::new();
    for message in messages {
        let role = match message.role {
            MessageRole::System => ROLE_SYSTEM,
            MessageRole::User => ROLE_USER,
            MessageRole::Assistant => ROLE_ASSISTANT,
            MessageRole::Tool => ROLE_TOOL,
        };
        rendered.push_str(role);
        if let Some(tool_call_id) = &message.tool_call_id {
            rendered.push_str(TOOL_RESULT_PREFIX);
            rendered.push_str(tool_call_id);
            rendered.push(']');
        }
        rendered.push('：');
        rendered.push_str(&message.content);
        for call in &message.tool_calls {
            rendered.push('\n');
            rendered.push_str(TOOL_CALL_LINE_PREFIX);
            rendered.push_str(&call.id);
            rendered.push(' ');
            rendered.push_str(&call.name);
            rendered.push(' ');
            rendered.push_str(&call.arguments);
        }
        rendered.push('\n');
    }
    rendered
}

fn truncate_chars(value: &str, limit: usize) -> String {
    if value.chars().count() <= limit {
        return value.to_owned();
    }
    let mut truncated: String = value.chars().take(limit).collect();
    truncated.push_str(TRUNCATE_SUFFIX);
    truncated
}

/// 生成并持久化一次上下文压缩。
///
/// 返回 `Ok(None)` 表示消息不足、无需压缩；成功时追加 `Compaction` 记录与
/// `ContextCompacted` 事件，原始消息保持不变。
pub async fn compact_session(
    store: &Store,
    provider: &dyn ChatProvider,
    settings: &HarnessSettings,
    session_id: &str,
    instructions: Option<&str>,
    cancel: watch::Receiver<bool>,
) -> Result<Option<Compaction>, HarnessError> {
    let messages = store.list_messages(session_id).await?;
    if messages.len() <= 1 {
        return Ok(None);
    }
    let previous = store.latest_compaction(session_id).await?;
    let cut_index = choose_cut_index(&messages, settings.keep_recent_tokens);
    if cut_index == 0 {
        return Ok(None);
    }

    let tokens_before =
        estimate_context_tokens(&settings.system_prompt, &messages, previous.as_ref(), &[]);
    let mut transcript = String::new();
    if let Some(previous) = &previous {
        transcript.push_str(COMPACTION_PROMPT_HEADER);
        transcript.push_str(&previous.summary);
        transcript.push_str(COMPACTION_TRANSCRIPT_HEADER);
    } else {
        transcript.push_str(COMPACTION_PROMPT_HEADER);
        transcript.push_str(EMPTY_PREVIOUS_SUMMARY);
        transcript.push_str(COMPACTION_TRANSCRIPT_HEADER);
    }
    transcript.push_str(&render_transcript(&messages[..cut_index]));
    transcript.push_str(COMPACTION_INSTRUCTIONS_HEADER);
    transcript.push_str(instructions.unwrap_or(NO_EXTRA_INSTRUCTIONS));
    let transcript = truncate_chars(&transcript, settings.max_compaction_input_chars);

    let request = ChatRequest {
        model: settings.default_model.clone(),
        messages: vec![
            ChatMessage::system(COMPACTION_SYSTEM_PROMPT),
            ChatMessage::user(transcript),
        ],
        tools: Vec::new(),
    };
    let response = match provider.complete(request, cancel).await {
        Ok(response) => response,
        Err(ProviderError::Cancelled) => return Err(HarnessError::Cancelled),
        Err(error) => return Err(HarnessError::Provider(error)),
    };
    let summary = response.content.unwrap_or_default().trim().to_owned();
    if summary.is_empty() {
        return Err(HarnessError::Compaction(EMPTY_SUMMARY_ERROR));
    }

    let mut snapshot = serde_json::Map::new();
    snapshot.insert(
        snapshot_keys::SYSTEM_PROMPT.to_owned(),
        Value::String(settings.system_prompt.clone()),
    );
    snapshot.insert(
        snapshot_keys::MODEL.to_owned(),
        Value::String(settings.default_model.clone()),
    );
    let compaction = Compaction {
        summary,
        first_kept_message_id: Some(messages[cut_index].id.clone()),
        tokens_before,
        system_snapshot: Some(Value::Object(snapshot)),
    };
    store
        .append_compaction(session_id, compaction.clone())
        .await?;
    Ok(Some(compaction))
}

#[cfg(test)]
mod tests {
    use oc_protocol::{Compaction, MessageNode, MessageRole};

    use super::{build_chat_messages, choose_cut_index, estimate_tokens, needs_compaction};
    use crate::harness::settings::HarnessSettings;

    fn message(id: &str, role: MessageRole, content: &str) -> MessageNode {
        MessageNode {
            id: id.to_owned(),
            session_id: "session".to_owned(),
            parent_id: None,
            role,
            content: content.to_owned(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            created_at_ms: 0,
        }
    }

    #[test]
    fn compaction_projection_replaces_old_tail_with_summary() {
        let messages = vec![
            message("m1", MessageRole::User, "旧问题"),
            message("m2", MessageRole::Assistant, "旧回答"),
            message("m3", MessageRole::User, "新问题"),
        ];
        let compaction = Compaction {
            summary: "旧摘要".to_owned(),
            first_kept_message_id: Some("m3".to_owned()),
            tokens_before: 10,
            system_snapshot: None,
        };
        let projected = build_chat_messages("系统", &messages, Some(&compaction));
        assert_eq!(projected.len(), 3);
        assert_eq!(
            projected[1].content.as_deref(),
            Some("以下是对更早会话的压缩摘要，请将其视为已确认的历史上下文：\n旧摘要")
        );
        assert_eq!(projected[2].content.as_deref(), Some("新问题"));
    }

    #[test]
    fn cut_index_keeps_recent_messages_within_budget() {
        let messages = vec![
            message("m1", MessageRole::User, &"旧".repeat(200)),
            message("m2", MessageRole::Assistant, &"旧".repeat(200)),
            message("m3", MessageRole::User, "新"),
            message("m4", MessageRole::Assistant, "好"),
        ];
        assert_eq!(choose_cut_index(&messages, 20), 2);
    }

    #[test]
    fn needs_compaction_uses_configured_effective_limit() {
        let settings = HarnessSettings {
            context_window_tokens: 100,
            reserve_tokens: 40,
            keep_recent_tokens: 20,
            ..HarnessSettings::default()
        };
        let messages = vec![message("m1", MessageRole::User, &"长".repeat(200))];
        assert!(needs_compaction(&settings, &messages, None, &[]));
        assert!(estimate_tokens(&"长".repeat(200)) >= 100);
    }
}
