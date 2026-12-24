//! Core 启动配置、默认值与校验。
//!
//! 认证 Token 属于敏感信息：`Debug` 输出必须脱敏，且配置不得写入日志。

use std::fmt;

use oc_protocol::PROTOCOL_VERSION;

use crate::{DEFAULT_EVENT_PAGE_LIMIT, MAX_EVENT_PAGE_LIMIT};

/// Core 启动配置；未来可由配置文件、环境变量或桌面端启动参数解析。
#[derive(Clone)]
pub struct CoreConfig {
    auth_token: String,
    server_version: String,
    protocol_version: String,
    default_event_page_limit: u32,
    max_event_page_limit: u32,
}

impl fmt::Debug for CoreConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CoreConfig")
            .field("auth_token", &"<redacted>")
            .field("server_version", &self.server_version)
            .field("protocol_version", &self.protocol_version)
            .field("default_event_page_limit", &self.default_event_page_limit)
            .field("max_event_page_limit", &self.max_event_page_limit)
            .finish()
    }
}

impl CoreConfig {
    /// 使用默认分页配置创建 Core 配置。
    pub fn new(auth_token: impl Into<String>, server_version: impl Into<String>) -> Self {
        Self {
            auth_token: auth_token.into(),
            server_version: server_version.into(),
            protocol_version: PROTOCOL_VERSION.to_owned(),
            default_event_page_limit: DEFAULT_EVENT_PAGE_LIMIT,
            max_event_page_limit: MAX_EVENT_PAGE_LIMIT,
        }
    }

    /// 覆盖事件分页默认值与上限。
    ///
    /// 默认值必须在 `1..=max` 范围内，且上限不得超过协议允许的最大分页大小。
    pub fn with_event_page_limits(
        mut self,
        default_limit: u32,
        max_limit: u32,
    ) -> Result<Self, CoreConfigError> {
        self.default_event_page_limit = default_limit;
        self.max_event_page_limit = max_limit;
        self.validate()?;
        Ok(self)
    }

    /// 校验配置中的安全与分页不变量。
    pub fn validate(&self) -> Result<(), CoreConfigError> {
        if self.auth_token.trim().is_empty() {
            return Err(CoreConfigError::EmptyAuthToken);
        }
        if self.server_version.trim().is_empty() {
            return Err(CoreConfigError::EmptyServerVersion);
        }
        if self.max_event_page_limit == 0 || self.max_event_page_limit > MAX_EVENT_PAGE_LIMIT {
            return Err(CoreConfigError::InvalidMaxEventPageLimit);
        }
        if self.default_event_page_limit == 0
            || self.default_event_page_limit > self.max_event_page_limit
        {
            return Err(CoreConfigError::InvalidDefaultEventPageLimit);
        }
        Ok(())
    }

    pub(crate) fn auth_token(&self) -> &str {
        &self.auth_token
    }

    pub(crate) fn server_version(&self) -> &str {
        &self.server_version
    }

    pub(crate) fn protocol_version(&self) -> &str {
        &self.protocol_version
    }

    pub(crate) fn default_event_page_limit(&self) -> u32 {
        self.default_event_page_limit
    }

    pub(crate) fn max_event_page_limit(&self) -> u32 {
        self.max_event_page_limit
    }
}

/// CoreConfig 校验失败的原因。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CoreConfigError {
    /// 本地 IPC 认证 Token 不能为空。
    #[error("auth_token 不能为空")]
    EmptyAuthToken,
    /// Core 版本号不能为空。
    #[error("server_version 不能为空")]
    EmptyServerVersion,
    /// 事件最大分页配置越界。
    #[error("max_event_page_limit 必须在 1..={MAX_EVENT_PAGE_LIMIT} 范围内")]
    InvalidMaxEventPageLimit,
    /// 事件默认分页不在有效范围内。
    #[error("default_event_page_limit 必须大于 0 且不超过 max_event_page_limit")]
    InvalidDefaultEventPageLimit,
}
