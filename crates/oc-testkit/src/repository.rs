//! UnitOfWork 故障注入：在提交阶段返回存储错误并回滚事务。

use std::sync::Arc;

use oc_core::domain::error::StoreError;
use oc_core::domain::repositories::{
    CommitReceipt, RepoFuture, Repositories, UnitOfWork, UnitOfWorkFactory,
};

use crate::injector::{FaultInjector, Trigger};

/// 包装 [`UnitOfWorkFactory`]：命中触发规则时在 `commit` 返回
/// [`StoreError::Unavailable`] 并回滚底层事务。
pub struct FaultInjectingUnitOfWorkFactory {
    inner: Arc<dyn UnitOfWorkFactory>,
    injector: FaultInjector,
    message: String,
}

impl FaultInjectingUnitOfWorkFactory {
    /// 使用内部工厂、触发规则与错误消息创建装饰器。
    #[must_use]
    pub fn new(
        inner: Arc<dyn UnitOfWorkFactory>,
        trigger: Trigger,
        message: impl Into<String>,
    ) -> Self {
        Self {
            inner,
            injector: FaultInjector::new(trigger),
            message: message.into(),
        }
    }

    /// 返回故障门控（调用与注入计数）。
    #[must_use]
    pub fn injector(&self) -> &FaultInjector {
        &self.injector
    }
}

impl UnitOfWorkFactory for FaultInjectingUnitOfWorkFactory {
    fn begin(&self) -> RepoFuture<'_, Result<Box<dyn UnitOfWork>, StoreError>> {
        let fail_commit = self.injector.should_inject();
        let inner = Arc::clone(&self.inner);
        let message = self.message.clone();
        Box::pin(async move {
            let unit = inner.begin().await?;
            let wrapped = FaultInjectingUnitOfWork {
                inner: unit,
                fail_commit,
                message,
            };
            Ok(Box::new(wrapped) as Box<dyn UnitOfWork>)
        })
    }
}

struct FaultInjectingUnitOfWork {
    inner: Box<dyn UnitOfWork>,
    fail_commit: bool,
    message: String,
}

impl UnitOfWork for FaultInjectingUnitOfWork {
    fn repositories(&self) -> &Repositories {
        self.inner.repositories()
    }

    fn commit(self: Box<Self>) -> RepoFuture<'static, Result<CommitReceipt, StoreError>> {
        let Self {
            inner,
            fail_commit,
            message,
        } = *self;
        Box::pin(async move {
            if fail_commit {
                let _ = inner.rollback().await;
                return Err(StoreError::Unavailable(message));
            }
            inner.commit().await
        })
    }

    fn rollback(self: Box<Self>) -> RepoFuture<'static, Result<(), StoreError>> {
        let inner = self.inner;
        Box::pin(async move { inner.rollback().await })
    }
}

/// 复制仓储集合，并把 `unit_of_work` 替换为带故障注入的工厂。
///
/// 返回替换后的仓储集合与工厂句柄，句柄用于断言调用与注入次数。
#[must_use]
pub fn with_injected_unit_of_work_fault(
    repositories: &Repositories,
    trigger: Trigger,
    message: impl Into<String>,
) -> (Repositories, Arc<FaultInjectingUnitOfWorkFactory>) {
    let factory = Arc::new(FaultInjectingUnitOfWorkFactory::new(
        Arc::clone(&repositories.unit_of_work),
        trigger,
        message,
    ));
    let mut patched = repositories.clone();
    patched.unit_of_work = Arc::clone(&factory) as Arc<dyn UnitOfWorkFactory>;
    (patched, factory)
}
