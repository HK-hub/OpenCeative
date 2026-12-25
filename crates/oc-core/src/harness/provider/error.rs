//! Provider 错误分类与重试判定。

use serde::{Deserialize, Serialize};

/// Provider 错误分类；供重试策略、UI 与指标统一消费。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderErrorKind {
    /// Core 尚未配置 Provider。
    NotConfigured,
    /// 请求被取消信号中止。
    Cancelled,
    /// 认证或权限失败。
    Auth,
    /// 请求参数或协议内容非法。
    InvalidRequest,
    /// 限流或配额不足。
    RateLimited,
    /// 熔断器已打开，快速失败。
    CircuitOpen,
    /// 可重试的瞬态错误（网络、5xx）。
    Transient,
    /// 上下文超限，应交给上层压缩或显式失败。
    ContextOverflow,
    /// 协议解析失败或响应缺少必要字段。
    Protocol,
}

/// Provider 调用错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProviderError {
    /// Core 尚未配置 Provider。
    #[error("尚未配置可用的模型 Provider")]
    NotConfigured,
    /// 请求被取消信号中止。
    #[error("Provider 请求已取消")]
    Cancelled,
    /// HTTP 传输失败。
    #[error("Provider HTTP 请求失败：{0}")]
    Http(String),
    /// Provider 返回非成功 HTTP 状态。
    #[error("Provider 返回错误状态 {status}：{message}")]
    HttpStatus {
        /// HTTP 状态码。
        status: u16,
        /// 截断后的响应体诊断信息。
        message: String,
    },
    /// Provider 触发限流；携带可选的重试等待时间。
    #[error("Provider 触发限流，建议等待 {retry_after_ms:?}ms")]
    RateLimited {
        /// `Retry-After` 解析出的等待毫秒数。
        retry_after_ms: Option<u64>,
    },
    /// 熔断器处于打开或半开探测饱和状态。
    #[error("Provider 熔断器已打开，建议等待 {retry_after_ms:?}ms")]
    CircuitOpen {
        /// 距冷却结束的建议等待毫秒数；半开饱和时可能为 `Some(0)`。
        retry_after_ms: Option<u64>,
    },
    /// 认证失败。
    #[error("Provider 认证失败：{0}")]
    Auth(String),
    /// 请求无效。
    #[error("Provider 请求无效：{0}")]
    InvalidRequest(String),
    /// 上下文超限。
    #[error("模型上下文超限：{0}")]
    ContextOverflow(String),
    /// 协议解析失败或响应缺少必要字段。
    #[error("Provider 协议错误：{0}")]
    Protocol(String),
    /// 协议不受支持。
    #[error("不支持的 Provider 协议：{0}")]
    UnsupportedProtocol(String),
}

impl ProviderError {
    /// 返回稳定错误分类。
    pub fn kind(&self) -> ProviderErrorKind {
        match self {
            Self::NotConfigured => ProviderErrorKind::NotConfigured,
            Self::Cancelled => ProviderErrorKind::Cancelled,
            Self::Http(_) => ProviderErrorKind::Transient,
            Self::HttpStatus { status, .. } if (500..600).contains(status) => {
                ProviderErrorKind::Transient
            }
            Self::HttpStatus { status, .. } if *status == 401 || *status == 403 => {
                ProviderErrorKind::Auth
            }
            Self::HttpStatus { .. } => ProviderErrorKind::InvalidRequest,
            Self::RateLimited { .. } => ProviderErrorKind::RateLimited,
            Self::CircuitOpen { .. } => ProviderErrorKind::CircuitOpen,
            Self::Auth(_) => ProviderErrorKind::Auth,
            Self::InvalidRequest(_) => ProviderErrorKind::InvalidRequest,
            Self::ContextOverflow(_) => ProviderErrorKind::ContextOverflow,
            Self::Protocol(_) | Self::UnsupportedProtocol(_) => ProviderErrorKind::Protocol,
        }
    }

    /// 是否允许自动重试；副作用工具与认证/参数错误不重试。
    pub fn is_retryable(&self) -> bool {
        matches!(
            self.kind(),
            ProviderErrorKind::RateLimited | ProviderErrorKind::Transient
        )
    }

    /// 限流错误携带的建议等待时间。
    pub fn retry_after_ms(&self) -> Option<u64> {
        match self {
            Self::RateLimited { retry_after_ms } => *retry_after_ms,
            _ => None,
        }
    }

    /// 供 span 状态与失败码使用的稳定分类名。
    pub fn failure_kind_name(&self) -> &'static str {
        match self.kind() {
            ProviderErrorKind::NotConfigured => "not_configured",
            ProviderErrorKind::Cancelled => "cancelled",
            ProviderErrorKind::Auth => "auth",
            ProviderErrorKind::InvalidRequest => "invalid_request",
            ProviderErrorKind::RateLimited => "rate_limited",
            ProviderErrorKind::CircuitOpen => "circuit_open",
            ProviderErrorKind::Transient => "transient",
            ProviderErrorKind::ContextOverflow => "context_overflow",
            ProviderErrorKind::Protocol => "protocol",
        }
    }
}
