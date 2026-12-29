//! SQLite 记忆写入仓储：按作用域去重后插入或更新，并支持删除与召回计数。

use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, EntityTrait, ExprTrait, QueryFilter, QueryOrder,
    QuerySelect,
};

use crate::harness::memory::{
    MemoryDraft, MemoryEntry, MemoryError, MemoryFilter, MemoryScope, MemoryStore,
};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::hash::content_hash;
use crate::infrastructure::persistence::repositories::helpers::{new_id, now_ms};

/// SQLite 记忆仓储实现。
#[derive(Clone)]
pub struct SqliteMemoryStore {
    db: SqliteConn,
}

impl SqliteMemoryStore {
    /// 使用共享数据库连接创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl MemoryStore for SqliteMemoryStore {
    fn upsert(
        &self,
        draft: MemoryDraft,
    ) -> crate::harness::memory::MemoryFuture<'_, Result<MemoryEntry, MemoryError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let now = now_ms();
            let hash = content_hash(draft.scope.as_str(), &draft.scope_id, &draft.content);
            let existing = entities::memory_entry::Entity::find()
                .filter(entities::memory_entry::Column::Scope.eq(draft.scope.as_str()))
                .filter(entities::memory_entry::Column::ScopeId.eq(&draft.scope_id))
                .filter(entities::memory_entry::Column::ContentHash.eq(&hash))
                .one(&db)
                .await
                .map_err(store_error)?;
            if let Some(model) = existing {
                return update_existing(&db, model, draft, now).await;
            }
            let entry = MemoryEntry {
                id: new_id(),
                scope: draft.scope,
                scope_id: draft.scope_id,
                kind: draft.kind,
                content: draft.content,
                importance: draft.importance,
                pinned: draft.pinned,
                source: draft.source,
                trust: draft.trust,
                session_id: draft.session_id,
                created_at_ms: now,
                updated_at_ms: now,
                last_used_at_ms: None,
                use_count: 0,
                semantic_score_permille: None,
            };
            mappers::memory_to_model(&entry, hash)
                .insert(&db)
                .await
                .map_err(store_error)?;
            Ok(entry)
        })
    }

    fn get(
        &self,
        id: &str,
    ) -> crate::harness::memory::MemoryFuture<'_, Result<Option<MemoryEntry>, MemoryError>> {
        let db = self.db.clone();
        let id = id.to_owned();
        Box::pin(async move {
            let model = entities::memory_entry::Entity::find_by_id(id)
                .one(&db)
                .await
                .map_err(store_error)?;
            model
                .map(mappers::memory_to_domain)
                .transpose()
                .map_err(|error| MemoryError::Store(error.to_string()))
        })
    }

    fn delete(
        &self,
        id: &str,
    ) -> crate::harness::memory::MemoryFuture<'_, Result<bool, MemoryError>> {
        let db = self.db.clone();
        let id = id.to_owned();
        Box::pin(async move {
            let result = entities::memory_entry::Entity::delete_by_id(id)
                .exec(&db)
                .await
                .map_err(store_error)?;
            Ok(result.rows_affected > 0)
        })
    }

    fn list(
        &self,
        filter: MemoryFilter,
    ) -> crate::harness::memory::MemoryFuture<'_, Result<Vec<MemoryEntry>, MemoryError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let mut query = entities::memory_entry::Entity::find();
            if !filter.scopes.is_empty() {
                let scopes = scope_condition(&filter.scopes);
                query = query.filter(scopes);
            }
            if !filter.kinds.is_empty() {
                let kinds: Vec<String> = filter
                    .kinds
                    .iter()
                    .map(|kind| kind.as_str().to_owned())
                    .collect();
                query = query.filter(entities::memory_entry::Column::Kind.is_in(kinds));
            }
            query = query.order_by_desc(entities::memory_entry::Column::UpdatedAtMs);
            if let Some(limit) = filter.limit {
                query = query.limit(limit as u64);
            }
            let models = query.all(&db).await.map_err(store_error)?;
            models
                .into_iter()
                .map(mappers::memory_to_domain)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| MemoryError::Store(error.to_string()))
        })
    }

    fn record_recall(
        &self,
        ids: &[String],
        now_ms: u64,
    ) -> crate::harness::memory::MemoryFuture<'_, Result<(), MemoryError>> {
        let db = self.db.clone();
        let ids: Vec<String> = ids.to_vec();
        Box::pin(async move {
            if ids.is_empty() {
                return Ok(());
            }
            entities::memory_entry::Entity::update_many()
                .col_expr(
                    entities::memory_entry::Column::UseCount,
                    sea_orm::sea_query::Expr::col(entities::memory_entry::Column::UseCount).add(1),
                )
                .col_expr(
                    entities::memory_entry::Column::LastUsedAtMs,
                    sea_orm::sea_query::Expr::value(i64::try_from(now_ms).unwrap_or(i64::MAX)),
                )
                .filter(entities::memory_entry::Column::Id.is_in(ids))
                .exec(&db)
                .await
                .map_err(store_error)?;
            Ok(())
        })
    }
}

async fn update_existing(
    db: &SqliteConn,
    model: entities::memory_entry::Model,
    draft: MemoryDraft,
    now: u64,
) -> Result<MemoryEntry, MemoryError> {
    let mut active: entities::memory_entry::ActiveModel = model.clone().into();
    active.kind = sea_orm::ActiveValue::Set(draft.kind.as_str().to_owned());
    active.importance = sea_orm::ActiveValue::Set(i32::from(draft.importance));
    active.pinned = sea_orm::ActiveValue::Set(draft.pinned);
    active.source = sea_orm::ActiveValue::Set(draft.source.as_str().to_owned());
    active.trust = sea_orm::ActiveValue::Set(draft.trust.as_str().to_owned());
    active.updated_at_ms = sea_orm::ActiveValue::Set(i64::try_from(now).unwrap_or(i64::MAX));
    active.update(db).await.map_err(store_error)?;
    let mut entry =
        mappers::memory_to_domain(model).map_err(|error| MemoryError::Store(error.to_string()))?;
    entry.kind = draft.kind;
    entry.importance = draft.importance;
    entry.pinned = draft.pinned;
    entry.source = draft.source;
    entry.trust = draft.trust;
    entry.updated_at_ms = now;
    Ok(entry)
}

pub(super) fn scope_condition(scopes: &[(MemoryScope, String)]) -> Condition {
    let mut condition = Condition::any();
    for (scope, scope_id) in scopes {
        condition = condition.add(
            Condition::all()
                .add(entities::memory_entry::Column::Scope.eq(scope.as_str()))
                .add(entities::memory_entry::Column::ScopeId.eq(scope_id.clone())),
        );
    }
    condition
}

pub(super) fn store_error(error: sea_orm::DbErr) -> MemoryError {
    MemoryError::Store(error.to_string())
}
