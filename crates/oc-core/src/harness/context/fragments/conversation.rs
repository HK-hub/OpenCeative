//! 对话历史片段提供者：按压缩切点投影消息与工具调用。

use std::collections::BTreeSet;

use oc_protocol::{
    MessageAttachment, MessageAttachmentKind, MessageNode, MessageReasoningBlock,
    MessageReasoningKind, MessageRole,
};

use crate::harness::provider::{
    ChatContentPart, ChatMessage, ChatRole, ProviderToolCall, ReasoningBlock, ReasoningKind,
};

use super::super::index::compaction_start_index;
use super::super::ports::ContextFragmentProvider;
use super::super::types::ContextRequest;

const CONVERSATION_PRIORITY: i32 = 30;

/// 对话历史片段。
#[derive(Debug, Default)]
pub struct ConversationFragment;

impl ContextFragmentProvider for ConversationFragment {
    fn name(&self) -> &'static str {
        "conversation"
    }

    fn priority(&self) -> i32 {
        CONVERSATION_PRIORITY
    }

    fn provide(&self, request: &ContextRequest<'_>) -> Vec<ChatMessage> {
        let start = compaction_start_index(request.messages, request.compaction);
        let projected = request.messages[start..]
            .iter()
            .filter_map(project_message)
            .collect();
        stabilize_tool_pairing(projected)
    }
}

/// 保持模型请求中 assistant tool_calls 与对应 tool 结果相邻。
///
/// 后台/定时/团队通知可能在工具执行期间追加到 transcript（append-only 顺序），
/// 从而插在 assistant tool_call 与 tool 结果之间。Anthropic 要求 tool_result 紧随
/// tool_use，OpenAI 也要求 tool 消息紧随发起调用的 assistant；投影时把夹在中间
/// 的注入消息推迟到全部对应工具结果之后，transcript 原顺序保持不变。
fn stabilize_tool_pairing(messages: Vec<ChatMessage>) -> Vec<ChatMessage> {
    let mut output = Vec::with_capacity(messages.len());
    let mut index = 0;
    while index < messages.len() {
        let message = &messages[index];
        if message.role != ChatRole::Assistant || message.tool_calls.is_empty() {
            output.push(message.clone());
            index += 1;
            continue;
        }
        let expected: BTreeSet<&str> = message
            .tool_calls
            .iter()
            .map(|call| call.id.as_str())
            .collect();
        let mut tool_results = Vec::new();
        let mut deferred = Vec::new();
        let mut cursor = index + 1;
        while cursor < messages.len() && tool_results.len() < expected.len() {
            let candidate = &messages[cursor];
            match candidate.role {
                ChatRole::Tool => {
                    let matches_expected = candidate
                        .tool_call_id
                        .as_deref()
                        .is_some_and(|id| expected.contains(id));
                    let duplicate = tool_results.iter().any(|existing: &ChatMessage| {
                        existing.tool_call_id == candidate.tool_call_id
                    });
                    if !matches_expected || duplicate {
                        break;
                    }
                    tool_results.push(candidate.clone());
                }
                ChatRole::Assistant => break,
                ChatRole::User | ChatRole::System => deferred.push(candidate.clone()),
            }
            cursor += 1;
        }
        if tool_results.len() == expected.len() && !deferred.is_empty() {
            output.push(message.clone());
            output.extend(tool_results);
            output.extend(deferred);
            index = cursor;
        } else {
            output.push(message.clone());
            index += 1;
        }
    }
    output
}

fn project_message(node: &MessageNode) -> Option<ChatMessage> {
    match node.role {
        MessageRole::System => None,
        MessageRole::User => Some(user_message(node)),
        MessageRole::Assistant => Some(project_assistant(node)),
        MessageRole::Tool => Some(tool_message(node)),
    }
}

fn tool_message(node: &MessageNode) -> ChatMessage {
    let call_id = node.tool_call_id.clone().unwrap_or_default();
    if node.attachments.is_empty() {
        return ChatMessage::tool(call_id, node.content.clone());
    }
    let mut parts = Vec::with_capacity(node.attachments.len() + 1);
    if !node.content.is_empty() {
        parts.push(ChatContentPart::text(node.content.clone()));
    }
    for attachment in &node.attachments {
        if let Some(part) = attachment_part(attachment) {
            parts.push(part);
        }
    }
    ChatMessage::tool_parts(call_id, parts)
}

fn user_message(node: &MessageNode) -> ChatMessage {
    if node.attachments.is_empty() {
        return ChatMessage::user(node.content.clone());
    }
    let mut parts = Vec::with_capacity(node.attachments.len() + 1);
    if !node.content.is_empty() {
        parts.push(ChatContentPart::text(node.content.clone()));
    }
    for attachment in &node.attachments {
        if let Some(part) = attachment_part(attachment) {
            parts.push(part);
        }
    }
    ChatMessage::user_parts(parts)
}

fn attachment_part(attachment: &MessageAttachment) -> Option<ChatContentPart> {
    match attachment.kind {
        MessageAttachmentKind::Image => {
            if let Some(url) = &attachment.url {
                return Some(ChatContentPart::image(url.clone(), None));
            }
            attachment.data_base64.as_ref().map(|data| {
                ChatContentPart::image(format!("data:{};base64,{data}", attachment.mime_type), None)
            })
        }
        MessageAttachmentKind::File => {
            attachment
                .data_base64
                .as_ref()
                .map(|data| ChatContentPart::File {
                    name: attachment.name.clone(),
                    mime_type: attachment.mime_type.clone(),
                    data_base64: data.clone(),
                })
        }
    }
}

fn project_assistant(node: &MessageNode) -> ChatMessage {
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
    let reasoning = node.reasoning.iter().map(project_reasoning).collect();
    ChatMessage::assistant_with_reasoning(content, tool_calls, reasoning)
}

fn project_reasoning(block: &MessageReasoningBlock) -> ReasoningBlock {
    ReasoningBlock {
        kind: match block.kind {
            MessageReasoningKind::Text => ReasoningKind::Text,
            MessageReasoningKind::Redacted => ReasoningKind::Redacted,
        },
        text: block.text.clone(),
        signature: block.signature.clone(),
        encrypted_content: block.encrypted_content.clone(),
        provider_item_id: block.provider_item_id.clone(),
    }
}
