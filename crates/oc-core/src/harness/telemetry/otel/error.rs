//! OTel 适配器错误类型。

use super::settings::OtelSettingsError;

/// OTel 适配器初始化或关闭错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OtelError {
    /// 配置校验失败。
    #[error("OTel 配置无效：{0}")]
    InvalidSettings(#[from] OtelSettingsError),
    /// 导出器或 SDK 构建失败。
    #[error("OTel 导出器初始化失败：{0}")]
    Exporter(String),
    /// 关闭刷出失败。
    #[error("OTel 关闭刷出失败：{0}")]
    Shutdown(String),
    /// OTLP 请求头凭据解析失败。
    #[error("OTel 请求头凭据解析失败：{0}")]
    Credential(String),
}
