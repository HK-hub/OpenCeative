//! 仓储底层连接句柄：连接池（自管事务）或外部事务单元（由 UnitOfWork 提交）。
//!
//! 两种模式都实现 SeaORM `ConnectionTrait` 与 `TransactionTrait`：
//! - 池模式：仓储方法内部的 `begin()/commit()` 开启并结束真实事务；
//! - 事务模式：仓储方法内部的 `begin()/commit()` 退化为 `SAVEPOINT/RELEASE`，
//!   顶层事务由 `SqliteUnitOfWork::commit/rollback` 统一结束，保证单连接池下
//!   同一事务单元内的跨仓储写全部落在同一连接。

use std::fmt::{Debug, Display};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use async_trait::async_trait;
use sea_orm::{
    AccessMode, ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend, DbErr,
    ExecResult, IsolationLevel, QueryResult, Statement, TransactionError, TransactionOptions,
    TransactionTrait,
};
use tokio::sync::Mutex;

use crate::domain::error::StoreError;

const TRANSACTION_CLOSED_ERROR: &str = "SQLite 事务单元已结束，禁止继续使用事务作用域仓储";

/// 外部事务句柄：持有顶层 `DatabaseTransaction`，提交/回滚后置空。
pub(crate) struct TransactionHandle {
    inner: Mutex<Option<DatabaseTransaction>>,
}

impl TransactionHandle {
    /// 包装一个已开启的顶层事务。
    pub(crate) fn new(transaction: DatabaseTransaction) -> Self {
        Self {
            inner: Mutex::new(Some(transaction)),
        }
    }

    /// 取走顶层事务用于提交或回滚；重复调用返回 [`StoreError::TransactionClosed`]。
    pub(crate) async fn take(&self) -> Result<DatabaseTransaction, StoreError> {
        self.inner
            .lock()
            .await
            .take()
            .ok_or(StoreError::TransactionClosed)
    }
}

/// 仓储底层连接句柄：连接池或事务单元作用域。
#[derive(Clone)]
pub(crate) enum SqliteConn {
    /// 连接池模式：仓储自管事务。
    Pool(DatabaseConnection),
    /// 事务单元模式：共享外层事务。
    Transaction(Arc<TransactionHandle>),
}

impl SqliteConn {
    /// 构造池模式句柄。
    pub(crate) fn pool(connection: DatabaseConnection) -> Self {
        Self::Pool(connection)
    }

    /// 构造事务模式句柄。
    pub(crate) fn transaction(handle: Arc<TransactionHandle>) -> Self {
        Self::Transaction(handle)
    }
}

fn closed_error() -> DbErr {
    DbErr::Custom(TRANSACTION_CLOSED_ERROR.to_owned())
}

#[async_trait]
impl ConnectionTrait for SqliteConn {
    fn get_database_backend(&self) -> DbBackend {
        DbBackend::Sqlite
    }

    async fn execute_raw(&self, stmt: Statement) -> Result<ExecResult, DbErr> {
        match self {
            Self::Pool(connection) => connection.execute_raw(stmt).await,
            Self::Transaction(handle) => {
                let guard = handle.inner.lock().await;
                let transaction = guard.as_ref().ok_or_else(closed_error)?;
                transaction.execute_raw(stmt).await
            }
        }
    }

    async fn execute_unprepared(&self, sql: &str) -> Result<ExecResult, DbErr> {
        match self {
            Self::Pool(connection) => connection.execute_unprepared(sql).await,
            Self::Transaction(handle) => {
                let guard = handle.inner.lock().await;
                let transaction = guard.as_ref().ok_or_else(closed_error)?;
                transaction.execute_unprepared(sql).await
            }
        }
    }

    async fn query_one_raw(&self, stmt: Statement) -> Result<Option<QueryResult>, DbErr> {
        match self {
            Self::Pool(connection) => connection.query_one_raw(stmt).await,
            Self::Transaction(handle) => {
                let guard = handle.inner.lock().await;
                let transaction = guard.as_ref().ok_or_else(closed_error)?;
                transaction.query_one_raw(stmt).await
            }
        }
    }

    async fn query_all_raw(&self, stmt: Statement) -> Result<Vec<QueryResult>, DbErr> {
        match self {
            Self::Pool(connection) => connection.query_all_raw(stmt).await,
            Self::Transaction(handle) => {
                let guard = handle.inner.lock().await;
                let transaction = guard.as_ref().ok_or_else(closed_error)?;
                transaction.query_all_raw(stmt).await
            }
        }
    }
}

#[async_trait]
impl TransactionTrait for SqliteConn {
    type Transaction = DatabaseTransaction;

    async fn begin(&self) -> Result<DatabaseTransaction, DbErr> {
        match self {
            Self::Pool(connection) => connection.begin().await,
            Self::Transaction(handle) => {
                let guard = handle.inner.lock().await;
                let transaction = guard.as_ref().ok_or_else(closed_error)?;
                transaction.begin().await
            }
        }
    }

    async fn begin_with_config(
        &self,
        isolation_level: Option<IsolationLevel>,
        access_mode: Option<AccessMode>,
    ) -> Result<DatabaseTransaction, DbErr> {
        match self {
            Self::Pool(connection) => {
                connection
                    .begin_with_config(isolation_level, access_mode)
                    .await
            }
            Self::Transaction(handle) => {
                let guard = handle.inner.lock().await;
                let transaction = guard.as_ref().ok_or_else(closed_error)?;
                transaction
                    .begin_with_config(isolation_level, access_mode)
                    .await
            }
        }
    }

    async fn begin_with_options(
        &self,
        options: TransactionOptions,
    ) -> Result<DatabaseTransaction, DbErr> {
        match self {
            Self::Pool(connection) => connection.begin_with_options(options).await,
            Self::Transaction(handle) => {
                let guard = handle.inner.lock().await;
                let transaction = guard.as_ref().ok_or_else(closed_error)?;
                transaction.begin_with_options(options).await
            }
        }
    }

    async fn transaction<F, T, E>(&self, callback: F) -> Result<T, TransactionError<E>>
    where
        F: for<'c> FnOnce(
                &'c DatabaseTransaction,
            ) -> Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'c>>
            + Send,
        T: Send,
        E: Display + Debug + Send,
    {
        let transaction = self.begin().await.map_err(TransactionError::Connection)?;
        run_transaction_callback(transaction, callback).await
    }

    async fn transaction_with_config<F, T, E>(
        &self,
        callback: F,
        isolation_level: Option<IsolationLevel>,
        access_mode: Option<AccessMode>,
    ) -> Result<T, TransactionError<E>>
    where
        F: for<'c> FnOnce(
                &'c DatabaseTransaction,
            ) -> Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'c>>
            + Send,
        T: Send,
        E: Display + Debug + Send,
    {
        let transaction = self
            .begin_with_config(isolation_level, access_mode)
            .await
            .map_err(TransactionError::Connection)?;
        run_transaction_callback(transaction, callback).await
    }
}

async fn run_transaction_callback<F, T, E>(
    transaction: DatabaseTransaction,
    callback: F,
) -> Result<T, TransactionError<E>>
where
    F: for<'c> FnOnce(
            &'c DatabaseTransaction,
        ) -> Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'c>>
        + Send,
    T: Send,
    E: Display + Debug + Send,
{
    let result = callback(&transaction)
        .await
        .map_err(TransactionError::Transaction);
    if result.is_ok() {
        transaction
            .commit()
            .await
            .map_err(TransactionError::Connection)?;
    } else {
        transaction
            .rollback()
            .await
            .map_err(TransactionError::Connection)?;
    }
    result
}
