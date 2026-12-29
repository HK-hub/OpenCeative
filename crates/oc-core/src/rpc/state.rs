//! 连接握手状态与 Core 初始化错误。

use crate::config::CoreConfigError;
use crate::harness::outbox::OutboxError;
use crate::harness::settings::HarnessSettingsError;

/// 单个本地 IPC 连接的握手状态。
#[derive(Debug, Default, Clone)]
pub struct ConnectionState {
    pub(super) initialized: bool,
}

/// CoreService 初始化错误，聚合配置与 Harness 设置校验失败。
#[derive(Debug, thiserror::Error)]
pub enum CoreInitError {
    /// CoreConfig 校验失败。
    #[error(transparent)]
    Config(#[from] CoreConfigError),
    /// HarnessSettings 校验失败。
    #[error(transparent)]
    Settings(#[from] HarnessSettingsError),
    /// Outbox 分发器初始化失败。
    #[error(transparent)]
    Outbox(#[from] OutboxError),
}
