//! Mapper 层：SeaORM 实体模型与领域/协议值对象之间的双向转换。
//!
//! 所有 JSON 列的序列化、时间戳与枚举字符串转换都集中在这里，
//! Repository 不直接拼接字段，领域层不感知数据库表示。

use oc_protocol::{
    Compaction, Event, EventKind, MessageNode, MessageRole, Project, Session, SessionController,
    ToolCallSpec, WorktreeRef,
};
use serde_json::Value;

use crate::config_system::{
    ConfigDefinition, ConfigError, ConfigHistoryEntry, ConfigScopeType, ConfigValue,
    ConfigValueType,
};
use crate::constants::{event_kind, message_role};
use crate::domain::error::StoreError;
use crate::domain::models::{ApprovalRecord, RUN_SNAPSHOT_VERSION, RunSnapshot};
use crate::infrastructure::persistence::entities;

pub(crate) fn to_i64(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

pub(crate) fn to_u64(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

pub(crate) fn to_u32(value: i64) -> u32 {
    u32::try_from(value).unwrap_or(0)
}

pub(crate) fn u32_to_i64(value: u32) -> i64 {
    i64::from(value)
}

pub(crate) fn project_to_domain(model: entities::project::Model) -> Project {
    Project {
        id: model.id,
        path: model.path,
        name: model.name,
        created_at_ms: to_u64(model.created_at_ms),
    }
}

pub(crate) fn session_to_domain(
    model: entities::session::Model,
    worktree: Option<entities::worktree::Model>,
) -> Session {
    let controller = model
        .controller_client_id
        .map(|client_id| SessionController {
            client_id,
            lease_epoch: to_u64(model.controller_lease_epoch),
        });
    let worktree = worktree.map(|worktree| WorktreeRef {
        branch: worktree.branch,
        base_branch: worktree.base_branch,
        path: worktree.path,
    });
    Session {
        id: model.id,
        project_id: model.project_id,
        title: model.title,
        cwd: model.cwd,
        worktree,
        controller,
        created_at_ms: to_u64(model.created_at_ms),
        updated_at_ms: to_u64(model.updated_at_ms),
    }
}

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
    let tool_calls: Vec<ToolCallSpec> = serde_json::from_str(&model.tool_calls_json)?;
    Ok(MessageNode {
        id: model.id,
        session_id: model.session_id,
        parent_id: model.parent_id,
        role,
        content,
        tool_calls,
        tool_call_id: model.tool_call_id,
        created_at_ms: to_u64(model.created_at_ms),
    })
}

pub(crate) fn event_kind_to_str(kind: EventKind) -> &'static str {
    match kind {
        EventKind::SessionCreated => event_kind::SESSION_CREATED,
        EventKind::ControllerClaimed => event_kind::CONTROLLER_CLAIMED,
        EventKind::ControllerReleased => event_kind::CONTROLLER_RELEASED,
        EventKind::ControllerTransferred => event_kind::CONTROLLER_TRANSFERRED,
        EventKind::TurnStarted => event_kind::TURN_STARTED,
        EventKind::AssistantMessage => event_kind::ASSISTANT_MESSAGE,
        EventKind::ToolCallStarted => event_kind::TOOL_CALL_STARTED,
        EventKind::ToolCallCompleted => event_kind::TOOL_CALL_COMPLETED,
        EventKind::ApprovalRequested => event_kind::APPROVAL_REQUESTED,
        EventKind::ApprovalResolved => event_kind::APPROVAL_RESOLVED,
        EventKind::TurnCompleted => event_kind::TURN_COMPLETED,
        EventKind::TurnFailed => event_kind::TURN_FAILED,
        EventKind::TurnCancelled => event_kind::TURN_CANCELLED,
        EventKind::ContextCompacted => event_kind::CONTEXT_COMPACTED,
    }
}

pub(crate) fn parse_event_kind(value: &str) -> Option<EventKind> {
    match value {
        event_kind::SESSION_CREATED => Some(EventKind::SessionCreated),
        event_kind::CONTROLLER_CLAIMED => Some(EventKind::ControllerClaimed),
        event_kind::CONTROLLER_RELEASED => Some(EventKind::ControllerReleased),
        event_kind::CONTROLLER_TRANSFERRED => Some(EventKind::ControllerTransferred),
        event_kind::TURN_STARTED => Some(EventKind::TurnStarted),
        event_kind::ASSISTANT_MESSAGE => Some(EventKind::AssistantMessage),
        event_kind::TOOL_CALL_STARTED => Some(EventKind::ToolCallStarted),
        event_kind::TOOL_CALL_COMPLETED => Some(EventKind::ToolCallCompleted),
        event_kind::APPROVAL_REQUESTED => Some(EventKind::ApprovalRequested),
        event_kind::APPROVAL_RESOLVED => Some(EventKind::ApprovalResolved),
        event_kind::TURN_COMPLETED => Some(EventKind::TurnCompleted),
        event_kind::TURN_FAILED => Some(EventKind::TurnFailed),
        event_kind::TURN_CANCELLED => Some(EventKind::TurnCancelled),
        event_kind::CONTEXT_COMPACTED => Some(EventKind::ContextCompacted),
        _ => None,
    }
}

pub(crate) fn event_to_domain(model: entities::event::Model) -> Result<Event, StoreError> {
    let kind = parse_event_kind(&model.kind)
        .ok_or_else(|| StoreError::InvalidData(format!("未知事件类型：{}", model.kind)))?;
    let payload: Value = serde_json::from_str(&model.payload_json)?;
    Ok(Event {
        seq: to_u64(model.seq),
        session_id: model.session_id,
        kind,
        payload,
        created_at_ms: to_u64(model.created_at_ms),
    })
}

pub(crate) fn compaction_to_domain(
    model: entities::compaction::Model,
) -> Result<Compaction, StoreError> {
    let system_snapshot = model
        .system_snapshot_json
        .map(|raw| serde_json::from_str(&raw))
        .transpose()?;
    Ok(Compaction {
        summary: model.summary,
        first_kept_message_id: model.first_kept_message_id,
        tokens_before: to_u64(model.tokens_before),
        system_snapshot,
    })
}

pub(crate) fn compaction_to_model(
    id: String,
    session_id: String,
    compaction: &Compaction,
    now_ms: u64,
) -> Result<entities::compaction::ActiveModel, StoreError> {
    let system_snapshot_json = compaction
        .system_snapshot
        .as_ref()
        .map(serde_json::to_string)
        .transpose()?;
    Ok(entities::compaction::ActiveModel {
        id: sea_orm::ActiveValue::Set(id),
        session_id: sea_orm::ActiveValue::Set(session_id),
        summary: sea_orm::ActiveValue::Set(compaction.summary.clone()),
        first_kept_message_id: sea_orm::ActiveValue::Set(compaction.first_kept_message_id.clone()),
        tokens_before: sea_orm::ActiveValue::Set(to_i64(compaction.tokens_before)),
        system_snapshot_json: sea_orm::ActiveValue::Set(system_snapshot_json),
        created_at_ms: sea_orm::ActiveValue::Set(to_i64(now_ms)),
    })
}

pub(crate) fn config_definition_to_domain(
    model: entities::config_definition::Model,
) -> Result<ConfigDefinition, ConfigError> {
    let tags: Vec<String> = serde_json::from_str(&model.tags_json)
        .map_err(|error| ConfigError::Store(format!("配置 tags 损坏：{error}")))?;
    let value_type = ConfigValueType::parse(&model.value_type)
        .ok_or_else(|| ConfigError::Store(format!("未知配置类型：{}", model.value_type)))?;
    let default_value = serde_json::from_str(&model.default_value_json)
        .map_err(|error| ConfigError::Store(format!("配置默认值损坏：{error}")))?;
    let constraints = serde_json::from_str(&model.constraints_json)
        .map_err(|error| ConfigError::Store(format!("配置约束损坏：{error}")))?;
    Ok(ConfigDefinition {
        config_key: model.config_key,
        category: model.category,
        tags,
        value_type,
        default_value,
        description: model.description,
        constraints,
        is_secret_ref: model.is_secret_ref,
        is_editable: model.is_editable,
        created_at_ms: to_u64(model.created_at_ms),
        updated_at_ms: to_u64(model.updated_at_ms),
    })
}

pub(crate) fn config_value_to_domain(
    model: entities::config_value::Model,
) -> Result<ConfigValue, ConfigError> {
    let scope_type = ConfigScopeType::parse(&model.scope_type)
        .ok_or_else(|| ConfigError::Store(format!("未知配置作用域：{}", model.scope_type)))?;
    let value = serde_json::from_str(&model.value_json)
        .map_err(|error| ConfigError::Store(format!("配置值损坏：{error}")))?;
    Ok(ConfigValue {
        config_key: model.config_key,
        scope_type,
        scope_id: model.scope_id,
        value,
        version: to_u64(model.version),
        created_at_ms: to_u64(model.created_at_ms),
        updated_at_ms: to_u64(model.updated_at_ms),
    })
}

pub(crate) fn config_history_to_domain(
    model: entities::config_history::Model,
) -> Result<ConfigHistoryEntry, ConfigError> {
    let scope_type = ConfigScopeType::parse(&model.scope_type)
        .ok_or_else(|| ConfigError::Store(format!("未知配置作用域：{}", model.scope_type)))?;
    let old_value = model
        .old_value_json
        .map(|raw| serde_json::from_str(&raw))
        .transpose()
        .map_err(|error| ConfigError::Store(format!("配置历史旧值损坏：{error}")))?;
    let new_value = model
        .new_value_json
        .map(|raw| serde_json::from_str(&raw))
        .transpose()
        .map_err(|error| ConfigError::Store(format!("配置历史新值损坏：{error}")))?;
    Ok(ConfigHistoryEntry {
        id: model.id,
        config_key: model.config_key,
        scope_type,
        scope_id: model.scope_id,
        old_value,
        new_value,
        actor: model.actor,
        reason: model.reason,
        created_at_ms: to_u64(model.created_at_ms),
    })
}

pub(crate) fn run_snapshot_to_domain(
    model: entities::run_snapshot::Model,
) -> Result<RunSnapshot, StoreError> {
    let version = to_u32(model.version);
    if version != RUN_SNAPSHOT_VERSION {
        return Err(StoreError::UnsupportedSnapshotVersion {
            found: version,
            supported: RUN_SNAPSHOT_VERSION,
        });
    }
    let pending_tool_calls = serde_json::from_str(&model.pending_tool_calls_json)?;
    Ok(RunSnapshot {
        version,
        run_id: model.run_id,
        session_id: model.session_id,
        turn_id: model.turn_id,
        phase: model.phase,
        model_calls: to_u32(model.model_calls),
        pending_tool_calls,
        completed: model.completed,
        failure_reason: model.failure_reason,
        created_at_ms: to_u64(model.created_at_ms),
        updated_at_ms: to_u64(model.updated_at_ms),
    })
}

pub(crate) fn run_snapshot_to_model(
    snapshot: RunSnapshot,
    existing_created_at_ms: Option<i64>,
) -> Result<entities::run_snapshot::ActiveModel, StoreError> {
    let pending = serde_json::to_string(&snapshot.pending_tool_calls)?;
    let created_at_ms = existing_created_at_ms.unwrap_or_else(|| to_i64(snapshot.created_at_ms));
    Ok(entities::run_snapshot::ActiveModel {
        run_id: sea_orm::ActiveValue::Set(snapshot.run_id),
        version: sea_orm::ActiveValue::Set(to_i64(u64::from(snapshot.version))),
        session_id: sea_orm::ActiveValue::Set(snapshot.session_id),
        turn_id: sea_orm::ActiveValue::Set(snapshot.turn_id),
        phase: sea_orm::ActiveValue::Set(snapshot.phase),
        model_calls: sea_orm::ActiveValue::Set(to_i64(u64::from(snapshot.model_calls))),
        pending_tool_calls_json: sea_orm::ActiveValue::Set(pending),
        completed: sea_orm::ActiveValue::Set(snapshot.completed),
        failure_reason: sea_orm::ActiveValue::Set(snapshot.failure_reason),
        created_at_ms: sea_orm::ActiveValue::Set(created_at_ms),
        updated_at_ms: sea_orm::ActiveValue::Set(to_i64(snapshot.updated_at_ms)),
    })
}

pub(crate) fn approval_to_domain(model: entities::approval::Model) -> ApprovalRecord {
    ApprovalRecord {
        id: model.id,
        session_id: model.session_id,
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
