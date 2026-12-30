//! 子代理 fork 上下文复制：按上限复制父会话最近消息。

use super::super::runtime::SubagentRuntime;
use super::super::types::SubagentError;

const MAX_FORK_CONTEXT_MESSAGES: usize = 200;

pub(super) async fn fork_parent_messages(
    runtime: &SubagentRuntime,
    parent_session_id: &str,
    child_session_id: &str,
) -> Result<(), SubagentError> {
    let mut messages = runtime
        .repositories
        .messages
        .list_messages(parent_session_id)
        .await?;
    if messages.len() > MAX_FORK_CONTEXT_MESSAGES {
        messages = messages.split_off(messages.len() - MAX_FORK_CONTEXT_MESSAGES);
    }
    for message in messages {
        runtime
            .repositories
            .messages
            .append_message(crate::domain::models::MessageDraft {
                session_id: child_session_id.to_owned(),
                role: message.role,
                content: message.content,
                attachments: message.attachments,
                reasoning: message.reasoning,
                tool_calls: message.tool_calls,
                tool_call_id: message.tool_call_id,
            })
            .await?;
    }
    Ok(())
}
