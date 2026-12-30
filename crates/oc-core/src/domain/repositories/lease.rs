//! 运行时租约仓储端口：多进程 worker 互斥与 fencing。

use super::RepoFuture;
use crate::domain::error::StoreError;

/// 运行时租约记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeLease {
    /// 租约名称（例如 `worker.cron`）。
    pub name: String,
    /// 当前持有者标识。
    pub owner_id: String,
    /// fencing 序号；每次获取或接管递增。
    pub fence: u64,
    /// 获取时间（UTC Unix 毫秒）。
    pub acquired_at_ms: u64,
    /// 过期时间（UTC Unix 毫秒）。
    pub expires_at_ms: u64,
}

/// 运行时租约仓储：获取（含过期接管）、续约、释放与读取。
pub trait RuntimeLeaseRepository: Send + Sync {
    /// 获取或续租；被其他未过期持有者占用时返回 [`StoreError::LeaseConflict`]。
    fn acquire(
        &self,
        name: &str,
        owner_id: &str,
        ttl_ms: u64,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<RuntimeLease, StoreError>>;
    /// 以 owner+fence 条件续约，返回是否成功。
    fn renew(
        &self,
        name: &str,
        owner_id: &str,
        fence: u64,
        ttl_ms: u64,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<bool, StoreError>>;
    /// 以 owner+fence 条件释放，返回是否删除。
    fn release(
        &self,
        name: &str,
        owner_id: &str,
        fence: u64,
    ) -> RepoFuture<'_, Result<bool, StoreError>>;
    /// 读取当前租约。
    fn get(&self, name: &str) -> RepoFuture<'_, Result<Option<RuntimeLease>, StoreError>>;
}
