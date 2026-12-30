//! SQLite 运行时租约仓储：事务内 CAS 获取/接管、条件续约与释放。

use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, TransactionTrait};

use crate::domain::error::StoreError;
use crate::domain::repositories::{RepoFuture, RuntimeLease, RuntimeLeaseRepository};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers::{to_i64, to_u64};

/// SQLite 运行时租约仓储实现。
#[derive(Clone)]
pub struct SqliteRuntimeLeaseRepository {
    db: SqliteConn,
}

impl SqliteRuntimeLeaseRepository {
    /// 使用共享数据库连接创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl RuntimeLeaseRepository for SqliteRuntimeLeaseRepository {
    fn acquire(
        &self,
        name: &str,
        owner_id: &str,
        ttl_ms: u64,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<RuntimeLease, StoreError>> {
        let db = self.db.clone();
        let name = name.to_owned();
        let owner_id = owner_id.to_owned();
        Box::pin(async move {
            let tx = db.begin().await?;
            let existing = entities::runtime_lease::Entity::find_by_id(&name)
                .one(&tx)
                .await?;
            let exists = existing.is_some();
            let expires_at_ms = now_ms.saturating_add(ttl_ms);
            let (fence, acquired_at_ms) = match existing {
                None => (1_u64, now_ms),
                Some(model) => {
                    let expired = to_u64(model.expires_at_ms) <= now_ms;
                    let same_owner = model.owner_id == owner_id;
                    if !expired && !same_owner {
                        return Err(StoreError::LeaseConflict {
                            name,
                            owner_id: model.owner_id,
                        });
                    }
                    let acquired = if same_owner {
                        to_u64(model.acquired_at_ms)
                    } else {
                        now_ms
                    };
                    (to_u64(model.fence).saturating_add(1), acquired)
                }
            };
            let lease = RuntimeLease {
                name: name.clone(),
                owner_id: owner_id.clone(),
                fence,
                acquired_at_ms,
                expires_at_ms,
            };
            let active = entities::runtime_lease::ActiveModel {
                name: sea_orm::ActiveValue::Set(lease.name.clone()),
                owner_id: sea_orm::ActiveValue::Set(lease.owner_id.clone()),
                fence: sea_orm::ActiveValue::Set(to_i64(lease.fence)),
                acquired_at_ms: sea_orm::ActiveValue::Set(to_i64(lease.acquired_at_ms)),
                expires_at_ms: sea_orm::ActiveValue::Set(to_i64(lease.expires_at_ms)),
                updated_at_ms: sea_orm::ActiveValue::Set(to_i64(now_ms)),
            };
            if exists {
                active.update(&tx).await?;
            } else {
                active.insert(&tx).await?;
            }
            tx.commit().await?;
            Ok(lease)
        })
    }

    fn renew(
        &self,
        name: &str,
        owner_id: &str,
        fence: u64,
        ttl_ms: u64,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<bool, StoreError>> {
        let db = self.db.clone();
        let name = name.to_owned();
        let owner_id = owner_id.to_owned();
        Box::pin(async move {
            let result = entities::runtime_lease::Entity::update_many()
                .col_expr(
                    entities::runtime_lease::Column::ExpiresAtMs,
                    sea_orm::sea_query::Expr::value(to_i64(now_ms.saturating_add(ttl_ms))),
                )
                .col_expr(
                    entities::runtime_lease::Column::UpdatedAtMs,
                    sea_orm::sea_query::Expr::value(to_i64(now_ms)),
                )
                .filter(entities::runtime_lease::Column::Name.eq(name))
                .filter(entities::runtime_lease::Column::OwnerId.eq(owner_id))
                .filter(entities::runtime_lease::Column::Fence.eq(to_i64(fence)))
                .exec(&db)
                .await?;
            Ok(result.rows_affected == 1)
        })
    }

    fn release(
        &self,
        name: &str,
        owner_id: &str,
        fence: u64,
    ) -> RepoFuture<'_, Result<bool, StoreError>> {
        let db = self.db.clone();
        let name = name.to_owned();
        let owner_id = owner_id.to_owned();
        Box::pin(async move {
            let result = entities::runtime_lease::Entity::delete_many()
                .filter(entities::runtime_lease::Column::Name.eq(name))
                .filter(entities::runtime_lease::Column::OwnerId.eq(owner_id))
                .filter(entities::runtime_lease::Column::Fence.eq(to_i64(fence)))
                .exec(&db)
                .await?;
            Ok(result.rows_affected == 1)
        })
    }

    fn get(&self, name: &str) -> RepoFuture<'_, Result<Option<RuntimeLease>, StoreError>> {
        let db = self.db.clone();
        let name = name.to_owned();
        Box::pin(async move {
            let model = entities::runtime_lease::Entity::find_by_id(name)
                .one(&db)
                .await?;
            Ok(model.map(|model| RuntimeLease {
                name: model.name,
                owner_id: model.owner_id,
                fence: to_u64(model.fence),
                acquired_at_ms: to_u64(model.acquired_at_ms),
                expires_at_ms: to_u64(model.expires_at_ms),
            }))
        })
    }
}
