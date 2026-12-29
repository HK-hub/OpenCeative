//! SQLite UnitOfWork 适配器：顶层事务 + 事务作用域仓储集合。

use std::sync::Arc;

use sea_orm::{DatabaseConnection, TransactionTrait};

use crate::domain::error::StoreError;
use crate::domain::repositories::{
    CommitReceipt, RepoFuture, Repositories, UnitOfWork, UnitOfWorkFactory,
};
use crate::harness::clock::{Clock, SystemClock};

use super::connection::{SqliteConn, TransactionHandle};
use super::database::build_repositories;

/// SQLite UnitOfWork 工厂：每次 `begin` 在单连接池上开启一个顶层事务。
#[derive(Clone)]
pub(crate) struct SqliteUnitOfWorkFactory {
    db: DatabaseConnection,
}

impl SqliteUnitOfWorkFactory {
    /// 使用共享数据库连接创建工厂。
    pub(crate) fn new(db: DatabaseConnection) -> Self {
        Self { db }
    }
}

impl UnitOfWorkFactory for SqliteUnitOfWorkFactory {
    fn begin(&self) -> RepoFuture<'_, Result<Box<dyn UnitOfWork>, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let transaction = db.begin().await?;
            let handle = Arc::new(TransactionHandle::new(transaction));
            let conn = SqliteConn::transaction(Arc::clone(&handle));
            let repositories = build_repositories(conn, Arc::new(NoNestedUnitOfWork));
            Ok(Box::new(SqliteUnitOfWork {
                handle,
                repositories,
            }) as Box<dyn UnitOfWork>)
        })
    }
}

/// 事务作用域仓储集合中的工厂：拒绝嵌套事务单元，避免单连接池自锁。
struct NoNestedUnitOfWork;

impl UnitOfWorkFactory for NoNestedUnitOfWork {
    fn begin(&self) -> RepoFuture<'_, Result<Box<dyn UnitOfWork>, StoreError>> {
        Box::pin(async { Err(StoreError::NestedUnitOfWork) })
    }
}

/// SQLite UnitOfWork：持有顶层事务句柄与事务作用域仓储集合。
struct SqliteUnitOfWork {
    handle: Arc<TransactionHandle>,
    repositories: Repositories,
}

impl UnitOfWork for SqliteUnitOfWork {
    fn repositories(&self) -> &Repositories {
        &self.repositories
    }

    fn commit(self: Box<Self>) -> RepoFuture<'static, Result<CommitReceipt, StoreError>> {
        Box::pin(async move {
            let unit = *self;
            let transaction = unit.handle.take().await?;
            transaction.commit().await?;
            Ok(CommitReceipt {
                committed_at_ms: SystemClock.now_ms(),
            })
        })
    }

    fn rollback(self: Box<Self>) -> RepoFuture<'static, Result<(), StoreError>> {
        Box::pin(async move {
            let unit = *self;
            let transaction = unit.handle.take().await?;
            transaction.rollback().await?;
            Ok(())
        })
    }
}
