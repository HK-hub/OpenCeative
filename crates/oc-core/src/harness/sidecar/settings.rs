//! Sidecar 全局默认设置与范围校验。

use serde::{Deserialize, Serialize};

use super::types::SidecarConfig;

/// 默认握手超时（毫秒）。
pub const DEFAULT_SIDECAR_HANDSHAKE_TIMEOUT_MS: u64 = 10_000;
/// 默认单次请求超时（毫秒）。
pub const DEFAULT_SIDECAR_REQUEST_TIMEOUT_MS: u64 = 30_000;
/// 默认最大自动重启次数。
pub const DEFAULT_SIDECAR_MAX_RESTARTS: u32 = 3;
/// 默认重启退避（毫秒）。
pub const DEFAULT_SIDECAR_RESTART_BACKOFF_MS: u64 = 250;
/// 握手超时上限（毫秒）。
pub const MAX_SIDECAR_HANDSHAKE_TIMEOUT_MS: u64 = 120_000;
/// 单次请求超时上限（毫秒）。
pub const MAX_SIDECAR_REQUEST_TIMEOUT_MS: u64 = 600_000;
/// 自动重启次数上限。
pub const MAX_SIDECAR_MAX_RESTARTS: u32 = 10;
/// 重启退避上限（毫秒）。
pub const MAX_SIDECAR_RESTART_BACKOFF_MS: u64 = 10_000;

/// Sidecar 全局设置（配置中心 `sidecar.*`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SidecarSettings {
    /// 握手超时（毫秒）。
    pub handshake_timeout_ms: u64,
    /// 单次请求超时（毫秒）。
    pub request_timeout_ms: u64,
    /// 最大自动重启次数。
    pub max_restarts: u32,
    /// 重启退避（毫秒）。
    pub restart_backoff_ms: u64,
}

impl Default for SidecarSettings {
    fn default() -> Self {
        Self {
            handshake_timeout_ms: DEFAULT_SIDECAR_HANDSHAKE_TIMEOUT_MS,
            request_timeout_ms: DEFAULT_SIDECAR_REQUEST_TIMEOUT_MS,
            max_restarts: DEFAULT_SIDECAR_MAX_RESTARTS,
            restart_backoff_ms: DEFAULT_SIDECAR_RESTART_BACKOFF_MS,
        }
    }
}

impl SidecarSettings {
    /// 应用全局默认值到单个 Sidecar 配置（显式值优先）。
    pub fn apply_to(&self, config: &mut SidecarConfig) {
        config.handshake_timeout_ms = self.handshake_timeout_ms;
        config.request_timeout_ms = self.request_timeout_ms;
        config.max_restarts = self.max_restarts;
        config.restart_backoff_ms = self.restart_backoff_ms;
    }

    /// 校验范围。
    pub fn validate(&self) -> Result<(), String> {
        if self.handshake_timeout_ms == 0
            || self.handshake_timeout_ms > MAX_SIDECAR_HANDSHAKE_TIMEOUT_MS
        {
            return Err(format!(
                "sidecar.handshake_timeout_ms 必须在 1..={MAX_SIDECAR_HANDSHAKE_TIMEOUT_MS} 之间"
            ));
        }
        if self.request_timeout_ms == 0 || self.request_timeout_ms > MAX_SIDECAR_REQUEST_TIMEOUT_MS
        {
            return Err(format!(
                "sidecar.request_timeout_ms 必须在 1..={MAX_SIDECAR_REQUEST_TIMEOUT_MS} 之间"
            ));
        }
        if self.max_restarts > MAX_SIDECAR_MAX_RESTARTS {
            return Err(format!(
                "sidecar.max_restarts 不能超过 {MAX_SIDECAR_MAX_RESTARTS}"
            ));
        }
        if self.restart_backoff_ms > MAX_SIDECAR_RESTART_BACKOFF_MS {
            return Err(format!(
                "sidecar.restart_backoff_ms 不能超过 {MAX_SIDECAR_RESTART_BACKOFF_MS}"
            ));
        }
        Ok(())
    }
}
