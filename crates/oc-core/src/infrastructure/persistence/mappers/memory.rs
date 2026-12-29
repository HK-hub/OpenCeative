//! 记忆实体与领域值对象双向映射。

use crate::domain::error::StoreError;
use crate::harness::memory::{
    MAX_IMPORTANCE, MIN_IMPORTANCE, MemoryEntry, MemoryKind, MemoryScope, MemorySource, MemoryTrust,
};
use crate::infrastructure::persistence::entities;

use super::common::{to_i64, to_u64};

pub(crate) fn memory_to_domain(
    model: entities::memory_entry::Model,
) -> Result<MemoryEntry, StoreError> {
    Ok(MemoryEntry {
        id: model.id,
        scope: parse_scope(&model.scope)?,
        scope_id: model.scope_id,
        kind: parse_kind(&model.kind)?,
        content: model.content,
        importance: clamp_importance(model.importance),
        pinned: model.pinned,
        source: parse_source(&model.source)?,
        trust: parse_trust(&model.trust)?,
        session_id: model.session_id,
        created_at_ms: to_u64(model.created_at_ms),
        updated_at_ms: to_u64(model.updated_at_ms),
        last_used_at_ms: model.last_used_at_ms.map(to_u64),
        use_count: u32::try_from(model.use_count).unwrap_or_default(),
        semantic_score_permille: None,
    })
}

pub(crate) fn memory_to_model(
    entry: &MemoryEntry,
    content_hash: String,
) -> entities::memory_entry::ActiveModel {
    use sea_orm::ActiveValue;
    entities::memory_entry::ActiveModel {
        id: ActiveValue::Set(entry.id.clone()),
        session_id: ActiveValue::Set(entry.session_id.clone()),
        scope: ActiveValue::Set(entry.scope.as_str().to_owned()),
        scope_id: ActiveValue::Set(entry.scope_id.clone()),
        kind: ActiveValue::Set(entry.kind.as_str().to_owned()),
        content: ActiveValue::Set(entry.content.clone()),
        content_hash: ActiveValue::Set(content_hash),
        importance: ActiveValue::Set(i32::from(entry.importance)),
        pinned: ActiveValue::Set(entry.pinned),
        source: ActiveValue::Set(entry.source.as_str().to_owned()),
        trust: ActiveValue::Set(entry.trust.as_str().to_owned()),
        created_at_ms: ActiveValue::Set(to_i64(entry.created_at_ms)),
        updated_at_ms: ActiveValue::Set(to_i64(entry.updated_at_ms)),
        last_used_at_ms: ActiveValue::Set(entry.last_used_at_ms.map(to_i64)),
        use_count: ActiveValue::Set(i32::try_from(entry.use_count).unwrap_or(i32::MAX)),
    }
}

fn parse_scope(raw: &str) -> Result<MemoryScope, StoreError> {
    MemoryScope::parse(raw).ok_or_else(|| invalid(format!("未知记忆作用域：{raw}")))
}

fn parse_kind(raw: &str) -> Result<MemoryKind, StoreError> {
    MemoryKind::parse(raw).ok_or_else(|| invalid(format!("未知记忆类型：{raw}")))
}

fn parse_source(raw: &str) -> Result<MemorySource, StoreError> {
    MemorySource::parse(raw).ok_or_else(|| invalid(format!("未知记忆来源：{raw}")))
}

fn parse_trust(raw: &str) -> Result<MemoryTrust, StoreError> {
    MemoryTrust::parse(raw).ok_or_else(|| invalid(format!("未知记忆可信度：{raw}")))
}

fn invalid(message: String) -> StoreError {
    StoreError::InvalidData(message)
}

fn clamp_importance(raw: i32) -> u8 {
    u8::try_from(raw)
        .unwrap_or(MIN_IMPORTANCE)
        .clamp(MIN_IMPORTANCE, MAX_IMPORTANCE)
}
