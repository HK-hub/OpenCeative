//! 团队、成员与邮箱实体的领域双向映射。

use sea_orm::ActiveValue;

use crate::domain::error::StoreError;
use crate::harness::team::{Team, TeamMember, TeamMemberStatus, TeamMessage, TeamMessageKind};
use crate::infrastructure::persistence::entities;

use super::common::{to_i64, to_u64};

pub(crate) fn team_to_domain(model: entities::team::Model) -> Team {
    Team {
        lead_session_id: model.lead_session_id,
        name: model.name,
        created_at_ms: to_u64(model.created_at_ms),
        updated_at_ms: to_u64(model.updated_at_ms),
    }
}

pub(crate) fn team_to_model(team: &Team, project_id: &str) -> entities::team::ActiveModel {
    entities::team::ActiveModel {
        lead_session_id: ActiveValue::Set(team.lead_session_id.clone()),
        project_id: ActiveValue::Set(project_id.to_owned()),
        name: ActiveValue::Set(team.name.clone()),
        created_at_ms: ActiveValue::Set(to_i64(team.created_at_ms)),
        updated_at_ms: ActiveValue::Set(to_i64(team.updated_at_ms)),
    }
}

pub(crate) fn team_member_to_domain(
    model: entities::team_member::Model,
) -> Result<TeamMember, StoreError> {
    Ok(TeamMember {
        session_id: model.session_id,
        team_id: model.team_id,
        name: model.name,
        role: model.role,
        status: TeamMemberStatus::parse(&model.status).ok_or_else(|| {
            StoreError::InvalidData(format!("未知团队成员状态：{}", model.status))
        })?,
        created_at_ms: to_u64(model.created_at_ms),
        updated_at_ms: to_u64(model.updated_at_ms),
    })
}

pub(crate) fn team_member_to_model(member: &TeamMember) -> entities::team_member::ActiveModel {
    entities::team_member::ActiveModel {
        session_id: ActiveValue::Set(member.session_id.clone()),
        team_id: ActiveValue::Set(member.team_id.clone()),
        name: ActiveValue::Set(member.name.clone()),
        role: ActiveValue::Set(member.role.clone()),
        status: ActiveValue::Set(member.status.as_str().to_owned()),
        created_at_ms: ActiveValue::Set(to_i64(member.created_at_ms)),
        updated_at_ms: ActiveValue::Set(to_i64(member.updated_at_ms)),
    }
}

pub(crate) fn team_message_to_domain(
    model: entities::team_message::Model,
) -> Result<TeamMessage, StoreError> {
    Ok(TeamMessage {
        id: model.id,
        team_id: model.team_id,
        sender_session_id: model.sender_session_id,
        sender_name: model.sender_name,
        recipient_session_id: model.recipient_session_id,
        recipient_name: model.recipient_name,
        kind: TeamMessageKind::parse(&model.kind)
            .ok_or_else(|| StoreError::InvalidData(format!("未知团队消息类型：{}", model.kind)))?,
        content: model.content,
        created_at_ms: to_u64(model.created_at_ms),
        delivered_at_ms: model.delivered_at_ms.map(to_u64),
    })
}

pub(crate) fn team_message_to_model(message: &TeamMessage) -> entities::team_message::ActiveModel {
    entities::team_message::ActiveModel {
        id: ActiveValue::Set(message.id.clone()),
        team_id: ActiveValue::Set(message.team_id.clone()),
        sender_session_id: ActiveValue::Set(message.sender_session_id.clone()),
        sender_name: ActiveValue::Set(message.sender_name.clone()),
        recipient_session_id: ActiveValue::Set(message.recipient_session_id.clone()),
        recipient_name: ActiveValue::Set(message.recipient_name.clone()),
        kind: ActiveValue::Set(message.kind.as_str().to_owned()),
        content: ActiveValue::Set(message.content.clone()),
        created_at_ms: ActiveValue::Set(to_i64(message.created_at_ms)),
        delivered_at_ms: ActiveValue::Set(message.delivered_at_ms.map(to_i64)),
    }
}
