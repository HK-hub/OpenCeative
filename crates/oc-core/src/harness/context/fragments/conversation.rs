//! 对话历史片段提供者：按压缩切点投影消息与工具调用。

use oc_protocol::{MessageNode, MessageReasoningBlock, MessageReasoningKind, MessageRole};

use crate::harness::provider::{ChatMessage, ProviderToolCall, ReasoningBlock, ReasoningKind};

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
        request.messages[start..]
            .iter()
            .filter_map(project_message)
            .collect()
    }
}

fn project_message(node: &MessageNode) -> Option<ChatMessage> {
    match node.role {
        MessageRole::System => None,
        MessageRole::User => Some(ChatMessage::user(node.content.clone())),
        MessageRole::Assistant => Some(project_assistant(node)),
        MessageRole::Tool => Some(ChatMessage::tool(
            node.tool_call_id.clone().unwrap_or_default(),
            node.content.clone(),
        )),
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
