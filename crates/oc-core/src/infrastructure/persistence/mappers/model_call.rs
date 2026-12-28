//! 模型调用账单实体与领域值对象双向映射。

use crate::domain::error::StoreError;
use crate::domain::models::{ModelCallKind, ModelCallRecord};
use crate::harness::provider::CostSource;
use crate::infrastructure::persistence::entities;

use super::common::{to_i64, to_u64};

pub(crate) fn model_call_to_domain(
    model: entities::model_call::Model,
) -> Result<ModelCallRecord, StoreError> {
    let kind = ModelCallKind::parse(&model.kind)
        .ok_or_else(|| StoreError::InvalidData(format!("未知模型调用类型：{}", model.kind)))?;
    let cost_source = CostSource::parse(&model.cost_source)
        .ok_or_else(|| StoreError::InvalidData(format!("未知成本来源：{}", model.cost_source)))?;
    Ok(ModelCallRecord {
        id: model.id,
        project_id: model.project_id,
        session_id: model.session_id,
        run_id: model.run_id,
        turn_id: model.turn_id,
        kind,
        provider: model.provider,
        model: model.model,
        input_tokens: to_u64(model.input_tokens),
        output_tokens: to_u64(model.output_tokens),
        cache_read_tokens: to_u64(model.cache_read_tokens),
        cache_write_tokens: to_u64(model.cache_write_tokens),
        input_cost_micros: to_u64(model.input_cost_micros),
        output_cost_micros: to_u64(model.output_cost_micros),
        total_cost_micros: to_u64(model.total_cost_micros),
        cost_source,
        latency_ms: to_u64(model.latency_ms),
        created_at_ms: to_u64(model.created_at_ms),
    })
}

pub(crate) fn model_call_to_model(record: ModelCallRecord) -> entities::model_call::ActiveModel {
    entities::model_call::ActiveModel {
        id: sea_orm::ActiveValue::Set(record.id),
        project_id: sea_orm::ActiveValue::Set(record.project_id),
        session_id: sea_orm::ActiveValue::Set(record.session_id),
        run_id: sea_orm::ActiveValue::Set(record.run_id),
        turn_id: sea_orm::ActiveValue::Set(record.turn_id),
        kind: sea_orm::ActiveValue::Set(record.kind.as_str().to_owned()),
        provider: sea_orm::ActiveValue::Set(record.provider),
        model: sea_orm::ActiveValue::Set(record.model),
        input_tokens: sea_orm::ActiveValue::Set(to_i64(record.input_tokens)),
        output_tokens: sea_orm::ActiveValue::Set(to_i64(record.output_tokens)),
        cache_read_tokens: sea_orm::ActiveValue::Set(to_i64(record.cache_read_tokens)),
        cache_write_tokens: sea_orm::ActiveValue::Set(to_i64(record.cache_write_tokens)),
        input_cost_micros: sea_orm::ActiveValue::Set(to_i64(record.input_cost_micros)),
        output_cost_micros: sea_orm::ActiveValue::Set(to_i64(record.output_cost_micros)),
        total_cost_micros: sea_orm::ActiveValue::Set(to_i64(record.total_cost_micros)),
        cost_source: sea_orm::ActiveValue::Set(record.cost_source.as_str().to_owned()),
        latency_ms: sea_orm::ActiveValue::Set(to_i64(record.latency_ms)),
        created_at_ms: sea_orm::ActiveValue::Set(to_i64(record.created_at_ms)),
    }
}
