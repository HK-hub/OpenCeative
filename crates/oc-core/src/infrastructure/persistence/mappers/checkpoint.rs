//! 检查点、恢复操作日志实体与领域对象映射。

use sea_orm::ActiveValue;

use crate::domain::error::StoreError;
use crate::domain::repositories::{
    CheckpointDraft, CheckpointRecord, CheckpointRestoreDraft, CheckpointRestoreRecord,
    CheckpointRestoreStatus,
};
use crate::infrastructure::persistence::entities;

use super::common::{to_i64, to_u64};

pub(crate) fn checkpoint_to_domain(
    model: entities::session_checkpoint::Model,
) -> Result<CheckpointRecord, StoreError> {
    let kind = oc_protocol::CheckpointKind::parse(&model.kind)
        .ok_or_else(|| StoreError::InvalidData(format!("未知检查点类型：{}", model.kind)))?;
    let workspace_status = oc_protocol::CheckpointWorkspaceStatus::parse(&model.workspace_status)
        .ok_or_else(|| {
        StoreError::InvalidData(format!("未知检查点工作区状态：{}", model.workspace_status))
    })?;
    Ok(CheckpointRecord {
        id: model.id,
        session_id: model.session_id,
        ordinal: to_u64(model.ordinal),
        kind,
        label: model.label,
        run_id: model.run_id,
        turn_id: model.turn_id,
        anchor_message_id: model.anchor_message_id,
        workspace_backend: model.workspace_backend,
        workspace_ref: model.workspace_ref,
        workspace_status,
        file_count: to_u64(model.file_count),
        total_bytes: to_u64(model.total_bytes),
        todos_json: model.todos_json,
        origin_checkpoint_id: model.origin_checkpoint_id,
        created_at_ms: to_u64(model.created_at_ms),
    })
}

pub(crate) fn checkpoint_to_active_model(
    draft: &CheckpointDraft,
    ordinal: u64,
) -> entities::session_checkpoint::ActiveModel {
    entities::session_checkpoint::ActiveModel {
        id: ActiveValue::Set(draft.id.clone()),
        session_id: ActiveValue::Set(draft.session_id.clone()),
        ordinal: ActiveValue::Set(to_i64(ordinal)),
        kind: ActiveValue::Set(draft.kind.as_str().to_owned()),
        label: ActiveValue::Set(draft.label.clone()),
        run_id: ActiveValue::Set(draft.run_id.clone()),
        turn_id: ActiveValue::Set(draft.turn_id.clone()),
        anchor_message_id: ActiveValue::Set(draft.anchor_message_id.clone()),
        workspace_backend: ActiveValue::Set(draft.workspace_backend.clone()),
        workspace_ref: ActiveValue::Set(draft.workspace_ref.clone()),
        workspace_status: ActiveValue::Set(draft.workspace_status.as_str().to_owned()),
        file_count: ActiveValue::Set(to_i64(draft.file_count)),
        total_bytes: ActiveValue::Set(to_i64(draft.total_bytes)),
        todos_json: ActiveValue::Set(draft.todos_json.clone()),
        origin_checkpoint_id: ActiveValue::Set(draft.origin_checkpoint_id.clone()),
        created_at_ms: ActiveValue::Set(to_i64(draft.created_at_ms)),
    }
}

pub(crate) fn restore_to_domain(
    model: entities::session_checkpoint_restore::Model,
) -> Result<CheckpointRestoreRecord, StoreError> {
    let status = CheckpointRestoreStatus::parse(&model.status)
        .ok_or_else(|| StoreError::InvalidData(format!("未知恢复状态：{}", model.status)))?;
    Ok(CheckpointRestoreRecord {
        id: model.id,
        session_id: model.session_id,
        checkpoint_id: model.checkpoint_id,
        safety_checkpoint_id: model.safety_checkpoint_id,
        restore_conversation: model.restore_conversation,
        restore_workspace: model.restore_workspace,
        restore_todos: model.restore_todos,
        previous_head_message_id: model.previous_head_message_id,
        status,
        error_code: model.error_code,
        created_at_ms: to_u64(model.created_at_ms),
        updated_at_ms: to_u64(model.updated_at_ms),
    })
}

pub(crate) fn restore_to_active_model(
    draft: &CheckpointRestoreDraft,
) -> entities::session_checkpoint_restore::ActiveModel {
    entities::session_checkpoint_restore::ActiveModel {
        id: ActiveValue::Set(draft.id.clone()),
        session_id: ActiveValue::Set(draft.session_id.clone()),
        checkpoint_id: ActiveValue::Set(draft.checkpoint_id.clone()),
        safety_checkpoint_id: ActiveValue::Set(draft.safety_checkpoint_id.clone()),
        restore_conversation: ActiveValue::Set(draft.restore_conversation),
        restore_workspace: ActiveValue::Set(draft.restore_workspace),
        restore_todos: ActiveValue::Set(draft.restore_todos),
        previous_head_message_id: ActiveValue::Set(draft.previous_head_message_id.clone()),
        status: ActiveValue::Set(CheckpointRestoreStatus::Prepared.as_str().to_owned()),
        error_code: ActiveValue::Set(None),
        created_at_ms: ActiveValue::Set(to_i64(draft.created_at_ms)),
        updated_at_ms: ActiveValue::Set(to_i64(draft.created_at_ms)),
    }
}
