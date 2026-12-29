//! 跨仓储事务边界（Unit of Work）端口。

use crate::domain::error::StoreError;
use crate::domain::repositories::{RepoFuture, Repositories};

/// 事务提交回执。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitReceipt {
    /// 提交完成时间，UTC Unix 毫秒。
    pub committed_at_ms: u64,
}

/// 跨仓储事务单元：开启后全部读写都通过绑定到本事务的仓储集合完成。
///
/// 提交或回滚会消费事务单元；未显式结束时丢弃事务单元等价于回滚。
pub trait UnitOfWork: Send {
    /// 绑定到本事务的仓储集合；提交或回滚后不可继续使用。
    fn repositories(&self) -> &Repositories;

    /// 提交事务并消费事务单元。
    fn commit(self: Box<Self>) -> RepoFuture<'static, Result<CommitReceipt, StoreError>>;

    /// 回滚事务并消费事务单元。
    fn rollback(self: Box<Self>) -> RepoFuture<'static, Result<(), StoreError>>;
}

/// 事务单元工厂端口：由组合根装配到 [`Repositories`]。
pub trait UnitOfWorkFactory: Send + Sync {
    /// 开启一个新的事务单元。
    fn begin(&self) -> RepoFuture<'_, Result<Box<dyn UnitOfWork>, StoreError>>;
}

/// 在单元事务中执行操作：`Ok` 自动提交，`Err` 自动回滚并透传原错误。
pub async fn with_unit_of_work<T, E, F>(
    factory: &dyn UnitOfWorkFactory,
    operation: F,
) -> Result<T, E>
where
    E: From<StoreError>,
    F: AsyncFnOnce(&Repositories) -> Result<T, E>,
{
    let unit = factory.begin().await.map_err(E::from)?;
    match operation(unit.repositories()).await {
        Ok(value) => {
            unit.commit().await.map_err(E::from)?;
            Ok(value)
        }
        Err(error) => {
            let _ = unit.rollback().await;
            Err(error)
        }
    }
}
