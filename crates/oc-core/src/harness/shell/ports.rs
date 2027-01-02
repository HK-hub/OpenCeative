//! 用户 Shell 服务端口。

use std::future::Future;
use std::pin::Pin;

use super::settings::ShellSettingsError;
use super::types::{UserShellRequest, UserShellResult};
use crate::domain::error::StoreError;
use crate::harness::error::HarnessError;

/// 用户 Shell 异步结果类型。
pub type ShellFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 用户显式 Shell 执行端口。
pub trait UserShell: Send + Sync {
    /// 执行一条用户 Shell 命令；实现必须复用统一工具执行管线。
    fn execute<'a>(
        &'a self,
        request: UserShellRequest,
    ) -> ShellFuture<'a, Result<UserShellResult, ShellError>>;
    /// 请求取消指定会话中的运行中 Shell；返回是否找到并发送取消信号。
    fn cancel(&self, session_id: &str, shell_id: &str) -> bool;
}

/// Shell 服务错误。
#[derive(Debug, thiserror::Error)]
pub enum ShellError {
    /// 会话不存在。
    #[error("会话不存在")]
    SessionNotFound,
    /// Shell 模式已通过配置禁用。
    #[error("Shell 模式已禁用")]
    Disabled,
    /// 请求参数无效（空命令、超长或重复标识）。
    #[error("Shell 请求无效：{0}")]
    InvalidRequest(String),
    /// 会话并发 Shell 数量已达上限。
    #[error("该会话运行中的 Shell 已达到上限 {max}")]
    TooManyRunning {
        /// 配置上限。
        max: u32,
    },
    /// 存储失败。
    #[error(transparent)]
    Store(#[from] StoreError),
    /// Harness 执行或作用域解析失败。
    #[error(transparent)]
    Harness(#[from] HarnessError),
    /// 配置校验失败。
    #[error(transparent)]
    Settings(#[from] ShellSettingsError),
}

impl ShellError {
    /// 返回 RPC 映射使用的稳定失败码。
    pub fn failure_code(&self) -> &'static str {
        match self {
            Self::SessionNotFound => "session_not_found",
            Self::Disabled => "shell_disabled",
            Self::InvalidRequest(_) => "invalid_shell_request",
            Self::TooManyRunning { .. } => "shell_concurrency_limit",
            Self::Store(_) => "store_error",
            Self::Harness(error) => error.failure_code(),
            Self::Settings(_) => "harness_settings_error",
        }
    }
}
