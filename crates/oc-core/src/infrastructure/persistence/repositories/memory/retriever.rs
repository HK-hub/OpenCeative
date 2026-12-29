//! SQLite 记忆检索仓储：用作用域 + 词面子串做候选过滤，排序交回领域层。

use sea_orm::{ColumnTrait, Condition, EntityTrait, QueryFilter, QueryOrder, QuerySelect};

use crate::harness::memory::{MemoryEntry, MemoryError, MemoryQuery, MemoryRetriever};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::store::{scope_condition, store_error};

/// 候选超额取样倍数；先多取再排序，避免数据库排序吞掉好结果。
const CANDIDATE_OVERSAMPLE: u64 = 6;

/// SQLite 记忆检索实现。
#[derive(Clone)]
pub struct SqliteMemoryRetriever {
    db: SqliteConn,
}

impl SqliteMemoryRetriever {
    /// 使用共享数据库连接创建检索器。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl MemoryRetriever for SqliteMemoryRetriever {
    fn retrieve(
        &self,
        query: MemoryQuery,
    ) -> crate::harness::memory::MemoryFuture<'_, Result<Vec<MemoryEntry>, MemoryError>> {
        let db = self.db.clone();
        Box::pin(async move {
            if query.scopes.is_empty() {
                return Ok(Vec::new());
            }
            let mut filter = Condition::all().add(scope_condition(&query.scopes));
            let terms = match_condition(&query.terms, query.include_pinned);
            if let Some(condition) = terms {
                filter = filter.add(condition);
            } else if !query.include_pinned {
                return Ok(Vec::new());
            }
            let limit = (query.limit.max(1) as u64).saturating_mul(CANDIDATE_OVERSAMPLE);
            let models = entities::memory_entry::Entity::find()
                .filter(filter)
                .order_by_desc(entities::memory_entry::Column::UpdatedAtMs)
                .limit(limit)
                .all(&db)
                .await
                .map_err(store_error)?;
            models
                .into_iter()
                .map(mappers::memory_to_domain)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| MemoryError::Store(error.to_string()))
        })
    }
}

fn match_condition(terms: &[String], include_pinned: bool) -> Option<Condition> {
    if terms.is_empty() {
        return include_pinned
            .then(|| Condition::all().add(entities::memory_entry::Column::Pinned.eq(true)));
    }
    let mut any = Condition::any();
    for term in terms {
        any = any.add(entities::memory_entry::Column::Content.contains(term));
    }
    if include_pinned {
        any = any.add(entities::memory_entry::Column::Pinned.eq(true));
    }
    Some(any)
}
