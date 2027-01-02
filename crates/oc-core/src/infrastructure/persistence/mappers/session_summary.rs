//! 会话摘要检查点实体与领域读模型互转。

use oc_protocol::SessionSummary;
use sea_orm::ActiveValue;

use super::common::{to_i64, to_u32, to_u64, u32_to_i64};
use crate::domain::projection::session_summary::SessionSummaryRecord;
use crate::infrastructure::persistence::entities;

/// 实体行转换为带检查点版本的摘要记录。
pub(crate) fn session_summary_to_record(
    model: entities::session_summary::Model,
) -> SessionSummaryRecord {
    SessionSummaryRecord {
        schema_version: to_u32(model.schema_version),
        summary: SessionSummary {
            session_id: model.session_id,
            title: model.title,
            cwd: model.cwd,
            parent_session_id: model.parent_session_id,
            controller_client_id: model.controller_client_id,
            controller_lease_epoch: to_u64(model.controller_lease_epoch),
            last_event_seq: to_u64(model.last_event_seq),
            turns_started: to_u64(model.turns_started),
            turns_completed: to_u64(model.turns_completed),
            turns_failed: to_u64(model.turns_failed),
            turns_cancelled: to_u64(model.turns_cancelled),
            assistant_messages: to_u64(model.assistant_messages),
            tool_calls_started: to_u64(model.tool_calls_started),
            tool_calls_completed: to_u64(model.tool_calls_completed),
            tool_calls_failed: to_u64(model.tool_calls_failed),
            approvals_requested: to_u64(model.approvals_requested),
            approvals_resolved: to_u64(model.approvals_resolved),
            compactions: to_u64(model.compactions),
            recovery_attempts: to_u64(model.recovery_attempts),
            subagents_started: to_u64(model.subagents_started),
            subagents_completed: to_u64(model.subagents_completed),
            created_at_ms: to_u64(model.created_at_ms),
            updated_at_ms: to_u64(model.updated_at_ms),
            last_context_tokens: to_u64(model.last_context_tokens),
            input_tokens_total: to_u64(model.input_tokens_total),
            output_tokens_total: to_u64(model.output_tokens_total),
            cache_read_tokens_total: to_u64(model.cache_read_tokens_total),
            cache_write_tokens_total: to_u64(model.cache_write_tokens_total),
            last_model: model.last_model,
        },
    }
}

/// 把领域摘要转换为可写入的 `ActiveModel`（覆盖全部可变列）。
pub(crate) fn session_summary_to_active_model(
    schema_version: u32,
    summary: &SessionSummary,
) -> entities::session_summary::ActiveModel {
    entities::session_summary::ActiveModel {
        session_id: ActiveValue::Set(summary.session_id.clone()),
        schema_version: ActiveValue::Set(u32_to_i64(schema_version)),
        last_event_seq: ActiveValue::Set(to_i64(summary.last_event_seq)),
        title: ActiveValue::Set(summary.title.clone()),
        cwd: ActiveValue::Set(summary.cwd.clone()),
        parent_session_id: ActiveValue::Set(summary.parent_session_id.clone()),
        controller_client_id: ActiveValue::Set(summary.controller_client_id.clone()),
        controller_lease_epoch: ActiveValue::Set(to_i64(summary.controller_lease_epoch)),
        turns_started: ActiveValue::Set(to_i64(summary.turns_started)),
        turns_completed: ActiveValue::Set(to_i64(summary.turns_completed)),
        turns_failed: ActiveValue::Set(to_i64(summary.turns_failed)),
        turns_cancelled: ActiveValue::Set(to_i64(summary.turns_cancelled)),
        assistant_messages: ActiveValue::Set(to_i64(summary.assistant_messages)),
        tool_calls_started: ActiveValue::Set(to_i64(summary.tool_calls_started)),
        tool_calls_completed: ActiveValue::Set(to_i64(summary.tool_calls_completed)),
        tool_calls_failed: ActiveValue::Set(to_i64(summary.tool_calls_failed)),
        approvals_requested: ActiveValue::Set(to_i64(summary.approvals_requested)),
        approvals_resolved: ActiveValue::Set(to_i64(summary.approvals_resolved)),
        compactions: ActiveValue::Set(to_i64(summary.compactions)),
        recovery_attempts: ActiveValue::Set(to_i64(summary.recovery_attempts)),
        subagents_started: ActiveValue::Set(to_i64(summary.subagents_started)),
        subagents_completed: ActiveValue::Set(to_i64(summary.subagents_completed)),
        created_at_ms: ActiveValue::Set(to_i64(summary.created_at_ms)),
        updated_at_ms: ActiveValue::Set(to_i64(summary.updated_at_ms)),
        last_context_tokens: ActiveValue::Set(to_i64(summary.last_context_tokens)),
        input_tokens_total: ActiveValue::Set(to_i64(summary.input_tokens_total)),
        output_tokens_total: ActiveValue::Set(to_i64(summary.output_tokens_total)),
        cache_read_tokens_total: ActiveValue::Set(to_i64(summary.cache_read_tokens_total)),
        cache_write_tokens_total: ActiveValue::Set(to_i64(summary.cache_write_tokens_total)),
        last_model: ActiveValue::Set(summary.last_model.clone()),
    }
}
