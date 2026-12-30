//! 多进程 worker 租约：配置、获取与续约守卫。
//!
//! 租约通过 SQLite `runtime_leases` 表与 fencing 序号保证同一 worker 角色
//! 在任意时刻只有一个进程执行；进程崩溃后租约到期，其他进程可接管。

mod guard;
mod settings;

pub use guard::{LeaseGuard, WorkerLease};
pub use settings::{
    DEFAULT_LEASE_RENEW_INTERVAL_MS, DEFAULT_LEASE_TTL_MS, LeaseSettings,
    MAX_LEASE_RENEW_INTERVAL_MS, MAX_LEASE_TTL_MS, MIN_LEASE_RENEW_INTERVAL_MS, MIN_LEASE_TTL_MS,
};
