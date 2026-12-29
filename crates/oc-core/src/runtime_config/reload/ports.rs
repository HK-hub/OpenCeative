//! 设置重载端口。

use std::future::Future;
use std::pin::Pin;

use super::types::{SettingsReloadReport, SettingsReloadStatus};
use crate::runtime_config::RuntimeConfigError;

/// 设置重载异步结果类型。
pub type ReloadFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 运行期设置重载端口；实现必须幂等且失败时保留上一代快照。
pub trait SettingsReloader: Send + Sync {
    /// 从配置中心重新解析设置并原子发布；成功后返回报告。
    fn reload(&self) -> ReloadFuture<'_, Result<SettingsReloadReport, RuntimeConfigError>>;
    /// 返回最近一次重载状态。
    fn status(&self) -> SettingsReloadStatus;
}
