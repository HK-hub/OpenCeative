//! 消息角色枚举与实体到领域消息映射。

use oc_protocol::{MessageNode, MessageRole, ToolCallSpec};
use sea_orm::ActiveValue;

use super::common::to_u64;
use crate::constants::message_role;
use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;

pub(crate) fn message_role_to_str(role: MessageRole) -> &'static str {
    match role {
        MessageRole::System => message_role::SYSTEM,
        MessageRole::User => message_role::USER,
        MessageRole::Assistant => message_role::ASSISTANT,
        MessageRole::Tool => message_role::TOOL,
    }
}

pub(crate) fn parse_message_role(value: &str) -> Option<MessageRole> {
    match value {
        message_role::SYSTEM => Some(MessageRole::System),
        message_role::USER => Some(MessageRole::User),
        message_role::ASSISTANT => Some(MessageRole::Assistant),
        message_role::TOOL => Some(MessageRole::Tool),
        _ => None,
    }
}

pub(crate) fn message_to_domain(
    model: entities::message::Model,
) -> Result<MessageNode, StoreError> {
    let role = parse_message_role(&model.role)
        .ok_or_else(|| StoreError::InvalidData(format!("未知消息角色：{}", model.role)))?;
    let content: String = serde_json::from_str(&model.content_json)?;
    let attachments = serde_json::from_str(&model.attachments_json)?;
    let tool_calls: Vec<ToolCallSpec> = serde_json::from_str(&model.tool_calls_json)?;
    let reasoning = serde_json::from_str(&model.reasoning_json)?;
    Ok(MessageNode {
        id: model.id,
        session_id: model.session_id,
        parent_id: model.parent_id,
        role,
        content,
        attachments,
        reasoning,
        tool_calls,
        tool_call_id: model.tool_call_id,
        created_at_ms: to_u64(model.created_at_ms),
    })
}

/// 将消息领域/协议对象转换为 SeaORM ActiveModel（用于日志重建投影）。
pub(crate) fn message_to_active_model(
    message: &MessageNode,
) -> Result<entities::message::ActiveModel, StoreError> {
    Ok(entities::message::ActiveModel {
        id: ActiveValue::Set(message.id.clone()),
        session_id: ActiveValue::Set(message.session_id.clone()),
        parent_id: ActiveValue::Set(message.parent_id.clone()),
        role: ActiveValue::Set(message_role_to_str(message.role).to_owned()),
        content_json: ActiveValue::Set(serde_json::to_string(&message.content)?),
        attachments_json: ActiveValue::Set(serde_json::to_string(&message.attachments)?),
        tool_calls_json: ActiveValue::Set(serde_json::to_string(&message.tool_calls)?),
        reasoning_json: ActiveValue::Set(serde_json::to_string(&message.reasoning)?),
        tool_call_id: ActiveValue::Set(message.tool_call_id.clone()),
        created_at_ms: ActiveValue::Set(super::common::to_i64(message.created_at_ms)),
    })
}
