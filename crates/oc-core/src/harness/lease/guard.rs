//! 进程级 worker 租约守卫：获取、续约与释放。

use std::sync::Arc;

use crate::domain::error::StoreError;
use crate::domain::repositories::{RuntimeLease, RuntimeLeaseRepository};
use crate::harness::clock::Clock;

/// 单个 worker 的租约配置与依赖。
pub struct WorkerLease {
    repository: Arc<dyn RuntimeLeaseRepository>,
    name: String,
    owner_id: String,
    ttl_ms: u64,
    clock: Arc<dyn Clock>,
}

impl WorkerLease {
    /// 创建 worker 租约描述。
    pub fn new(
        repository: Arc<dyn RuntimeLeaseRepository>,
        name: impl Into<String>,
        owner_id: impl Into<String>,
        ttl_ms: u64,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            repository,
            name: name.into(),
            owner_id: owner_id.into(),
            ttl_ms,
            clock,
        }
    }

    /// 租约名称。
    pub fn name(&self) -> &str {
        &self.name
    }

    /// 尝试获取租约；被其他未过期进程持有时返回 `Ok(None)`。
    pub async fn try_acquire(&self) -> Result<Option<LeaseGuard>, StoreError> {
        match self
            .repository
            .acquire(&self.name, &self.owner_id, self.ttl_ms, self.clock.now_ms())
            .await
        {
            Ok(lease) => Ok(Some(LeaseGuard {
                repository: Arc::clone(&self.repository),
                lease,
                ttl_ms: self.ttl_ms,
                clock: Arc::clone(&self.clock),
            })),
            Err(StoreError::LeaseConflict { .. }) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

/// 已持有的租约守卫；`renew` 失败表示失去租约，调用方应立即停止工作。
pub struct LeaseGuard {
    repository: Arc<dyn RuntimeLeaseRepository>,
    lease: RuntimeLease,
    ttl_ms: u64,
    clock: Arc<dyn Clock>,
}

impl LeaseGuard {
    /// 续约；返回 `false` 表示租约已被接管或释放。
    pub async fn renew(&self) -> Result<bool, StoreError> {
        self.repository
            .renew(
                &self.lease.name,
                &self.lease.owner_id,
                self.lease.fence,
                self.ttl_ms,
                self.clock.now_ms(),
            )
            .await
    }

    /// 释放租约；失败仅忽略（租约会自然过期）。
    pub async fn release(&self) {
        if let Err(error) = self
            .repository
            .release(&self.lease.name, &self.lease.owner_id, self.lease.fence)
            .await
        {
            tracing::warn!(error = %error, lease = %self.lease.name, "运行时租约释放失败");
        }
    }

    /// 当前 fencing 序号与过期时间，供诊断日志使用。
    pub fn lease(&self) -> &RuntimeLease {
        &self.lease
    }
}
