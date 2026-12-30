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
    /// 上游账户用量/配额已耗尽（不可重试，需等待额度恢复或切换账户）。
    UsageLimited,
    /// 熔断器已打开，快速失败。
    CircuitOpen,
    /// Provider 过载（HTTP 529）。
    Overloaded,
    /// 请求或响应超时。
    Timeout,
    /// 流在完成前中断。
    StreamAborted,
    /// 可重试的瞬态错误（网络、5xx）。
    Transient,
    /// 上下文超限，应交给上层压缩或显式失败。
    ContextOverflow,
    /// 协议解析失败或响应缺少必要字段。
    Protocol,
    /// Cassette 录制、回放或请求匹配失败。
    Cassette,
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
    /// 上游账户用量/配额已耗尽；与瞬时限流不同，自动重试无意义。
    #[error("Provider 账户用量或配额已耗尽：{0}")]
    UsageLimited(String),
    /// 熔断器处于打开或半开探测饱和状态。
    #[error("Provider 熔断器已打开，建议等待 {retry_after_ms:?}ms")]
    CircuitOpen {
        /// 距冷却结束的建议等待毫秒数；半开饱和时可能为 `Some(0)`。
        retry_after_ms: Option<u64>,
    },
    /// Provider 过载；`attempts` 为同一次逻辑调用内已发生的尝试次数。
    #[error("Provider 过载，已尝试 {attempts} 次，建议等待 {retry_after_ms:?}ms")]
    Overloaded {
        /// `Retry-After` 解析出的等待毫秒数。
        retry_after_ms: Option<u64>,
        /// 同一次逻辑调用内已发生的尝试次数（含首次请求）。
        attempts: u32,
    },
    /// 请求或响应超时。
    #[error("Provider 请求超时：{0}")]
    Timeout(String),
    /// 流在完成前中断。
    #[error("Provider 流中断：{0}")]
    StreamAborted(String),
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
    /// Cassette 录制、回放或请求匹配失败。
    #[error("Provider cassette 错误：{0}")]
    Cassette(String),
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
            Self::UsageLimited(_) => ProviderErrorKind::UsageLimited,
            Self::CircuitOpen { .. } => ProviderErrorKind::CircuitOpen,
            Self::Overloaded { .. } => ProviderErrorKind::Overloaded,
            Self::Timeout(_) => ProviderErrorKind::Timeout,
            Self::StreamAborted(_) => ProviderErrorKind::StreamAborted,
            Self::Auth(_) => ProviderErrorKind::Auth,
            Self::InvalidRequest(_) => ProviderErrorKind::InvalidRequest,
            Self::ContextOverflow(_) => ProviderErrorKind::ContextOverflow,
            Self::Protocol(_) | Self::UnsupportedProtocol(_) => ProviderErrorKind::Protocol,
            Self::Cassette(_) => ProviderErrorKind::Cassette,
        }
    }

    /// 是否允许自动重试；副作用工具与认证/参数错误不重试。
    pub fn is_retryable(&self) -> bool {
        matches!(
            self.kind(),
            ProviderErrorKind::RateLimited
                | ProviderErrorKind::Transient
                | ProviderErrorKind::Overloaded
                | ProviderErrorKind::Timeout
                | ProviderErrorKind::StreamAborted
        )
    }

    /// 限流错误携带的建议等待时间。
    pub fn retry_after_ms(&self) -> Option<u64> {
        match self {
            Self::RateLimited { retry_after_ms } => *retry_after_ms,
            Self::Overloaded { retry_after_ms, .. } => *retry_after_ms,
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
            ProviderErrorKind::UsageLimited => "usage_limited",
            ProviderErrorKind::CircuitOpen => "circuit_open",
            ProviderErrorKind::Overloaded => "overloaded",
            ProviderErrorKind::Timeout => "timeout",
            ProviderErrorKind::StreamAborted => "stream_aborted",
            ProviderErrorKind::Transient => "transient",
            ProviderErrorKind::ContextOverflow => "context_overflow",
            ProviderErrorKind::Protocol => "protocol",
            ProviderErrorKind::Cassette => "cassette",
        }
    }

    /// 按录制时的错误分类重建不含敏感正文的回放错误。
    pub fn from_kind(kind: ProviderErrorKind) -> Self {
        match kind {
            ProviderErrorKind::NotConfigured => Self::NotConfigured,
            ProviderErrorKind::Cancelled => Self::Cancelled,
            ProviderErrorKind::Auth => Self::Auth("回放记录的认证失败".to_owned()),
            ProviderErrorKind::InvalidRequest => {
                Self::InvalidRequest("回放记录的请求无效".to_owned())
            }
            ProviderErrorKind::RateLimited => Self::RateLimited {
                retry_after_ms: None,
            },
            ProviderErrorKind::UsageLimited => {
                Self::UsageLimited("回放记录的账户用量耗尽".to_owned())
            }
            ProviderErrorKind::CircuitOpen => Self::CircuitOpen {
                retry_after_ms: None,
            },
            ProviderErrorKind::Transient => Self::Http("回放记录的瞬态错误".to_owned()),
            ProviderErrorKind::Overloaded => Self::Overloaded {
                retry_after_ms: None,
                attempts: 0,
            },
            ProviderErrorKind::Timeout => Self::Timeout("回放记录的超时".to_owned()),
            ProviderErrorKind::StreamAborted => Self::StreamAborted("回放记录的流中断".to_owned()),
            ProviderErrorKind::ContextOverflow => {
                Self::ContextOverflow("回放记录的上下文超限".to_owned())
            }
            ProviderErrorKind::Protocol => Self::Protocol("回放记录的协议错误".to_owned()),
            ProviderErrorKind::Cassette => Self::Cassette("回放记录的 cassette 错误".to_owned()),
        }
    }
}
