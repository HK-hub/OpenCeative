//! 审批记录实体与领域值对象双向映射。

use crate::domain::models::ApprovalRecord;
use crate::infrastructure::persistence::entities;

use super::common::{to_i64, to_u32, to_u64, u32_to_i64};

pub(crate) fn approval_to_domain(model: entities::approval::Model) -> ApprovalRecord {
    ApprovalRecord {
        id: model.id,
        session_id: model.session_id,
        origin_session_id: model.origin_session_id,
        origin_label: model.origin_label,
        run_id: model.run_id,
        turn_id: model.turn_id,
        tool_call_id: model.tool_call_id,
        tool_name: model.tool_name,
        call_index: model.call_index.map(to_u32),
        arguments_digest: model.arguments_digest,
        risk: model.risk,
        summary: model.summary,
        expires_at_ms: model.expires_at_ms.map(to_u64),
        decision: model.decision,
        created_at_ms: to_u64(model.created_at_ms),
    }
}

pub(crate) fn approval_to_model(record: ApprovalRecord) -> entities::approval::ActiveModel {
    entities::approval::ActiveModel {
        id: sea_orm::ActiveValue::Set(record.id),
        session_id: sea_orm::ActiveValue::Set(record.session_id),
        origin_session_id: sea_orm::ActiveValue::Set(record.origin_session_id),
        origin_label: sea_orm::ActiveValue::Set(record.origin_label),
        tool_call_id: sea_orm::ActiveValue::Set(record.tool_call_id),
        risk: sea_orm::ActiveValue::Set(record.risk),
        summary: sea_orm::ActiveValue::Set(record.summary),
        expires_at_ms: sea_orm::ActiveValue::Set(record.expires_at_ms.map(to_i64)),
        decision: sea_orm::ActiveValue::Set(record.decision),
        created_at_ms: sea_orm::ActiveValue::Set(to_i64(record.created_at_ms)),
        run_id: sea_orm::ActiveValue::Set(record.run_id),
        turn_id: sea_orm::ActiveValue::Set(record.turn_id),
        tool_name: sea_orm::ActiveValue::Set(record.tool_name),
        call_index: sea_orm::ActiveValue::Set(record.call_index.map(u32_to_i64)),
        arguments_digest: sea_orm::ActiveValue::Set(record.arguments_digest),
    }
}
