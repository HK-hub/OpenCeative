//! 存储兼容门面。
//!
//! 所有 SQL/ORM 操作已迁移到 `infrastructure::persistence` 的 entities、
//! mappers 与 repositories；本模块只重导出兼容类型与时间辅助函数，
//! 不包含任何 SQL 语句。

pub use crate::domain::error::StoreError;
pub use crate::infrastructure::persistence::Store;

use crate::harness::clock::{Clock, SystemClock};

pub(crate) fn now_ms() -> u64 {
    SystemClock.now_ms()
}
