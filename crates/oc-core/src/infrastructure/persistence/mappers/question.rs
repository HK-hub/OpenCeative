//! 用户问题组实体与领域记录双向映射（JSON 问题列表与状态枚举集中转换）。

use sea_orm::ActiveValue;

use crate::domain::error::StoreError;
use crate::harness::question::{QuestionRecord, QuestionStatus};
use crate::infrastructure::persistence::entities;

use super::common::{to_i64, to_u64};

pub(crate) fn question_to_domain(
    model: entities::question_request::Model,
) -> Result<QuestionRecord, StoreError> {
    let questions = serde_json::from_str(&model.questions_json)?;
    let status = QuestionStatus::parse(&model.status)
        .ok_or_else(|| StoreError::InvalidData(format!("未知问题状态：{}", model.status)))?;
    Ok(QuestionRecord {
        id: model.id,
        session_id: model.session_id,
        run_id: model.run_id,
        turn_id: model.turn_id,
        tool_call_id: model.tool_call_id,
        controller_epoch: model.controller_epoch.map(to_u64),
        questions,
        status,
        created_at_ms: to_u64(model.created_at_ms),
        expires_at_ms: model.expires_at_ms.map(to_u64),
    })
}

pub(crate) fn question_to_model(
    record: QuestionRecord,
) -> Result<entities::question_request::ActiveModel, StoreError> {
    let questions_json = serde_json::to_string(&record.questions)?;
    Ok(entities::question_request::ActiveModel {
        id: ActiveValue::Set(record.id),
        session_id: ActiveValue::Set(record.session_id),
        run_id: ActiveValue::Set(record.run_id),
        turn_id: ActiveValue::Set(record.turn_id),
        tool_call_id: ActiveValue::Set(record.tool_call_id),
        controller_epoch: ActiveValue::Set(record.controller_epoch.map(to_i64)),
        questions_json: ActiveValue::Set(questions_json),
        status: ActiveValue::Set(record.status.as_str().to_owned()),
        answers_json: ActiveValue::Set(None),
        supplement: ActiveValue::Set(None),
        created_at_ms: ActiveValue::Set(to_i64(record.created_at_ms)),
        expires_at_ms: ActiveValue::Set(record.expires_at_ms.map(to_i64)),
        resolved_at_ms: ActiveValue::Set(None),
    })
}
