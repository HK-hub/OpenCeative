//! MCP Streamable HTTP OAuth 配置与校验。
//!
//! 支持三种流程：客户端凭据（SEP-1046）、授权码 + PKCE + 环回回调、
//! OAuth 2.0 设备授权（RFC 8628）。所有 URL 与超时在配置加载阶段严格校验，
//! 无效配置直接失败，不在运行时静默修正。

use serde::{Deserialize, Serialize};

use super::super::constants::{
    DEFAULT_MCP_OAUTH_CALLBACK_TIMEOUT_MS, MAX_MCP_DEVICE_POLL_INTERVAL_MS,
    MAX_MCP_OAUTH_CALLBACK_TIMEOUT_MS, MIN_MCP_DEVICE_POLL_INTERVAL_MS,
    MIN_MCP_OAUTH_CALLBACK_TIMEOUT_MS,
};
use super::super::error::McpError;

/// Streamable HTTP 的 OAuth 认证流程。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum McpOAuthFlow {
    /// 客户端凭据模式（SEP-1046，无人工交互）。
    #[default]
    ClientCredentials,
    /// 授权码 + PKCE + 环回回调（人工在浏览器完成授权）。
    AuthorizationCode,
    /// OAuth 2.0 设备授权（RFC 8628）：展示 user_code 并轮询 token 端点。
    DeviceCode,
}

fn default_oauth_open_browser() -> bool {
    true
}

/// Streamable HTTP 的 OAuth 认证配置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpOAuthConfig {
    /// 预注册客户端 ID；授权码模式下留空时尝试动态客户端注册（DCR）。
    #[serde(default)]
    pub client_id: String,
    /// OAuth 客户端元数据文档 URL（SEP-991 / draft-ietf-oauth-client-id-metadata-document）；
    /// 提供且未配置 `client_id` 时作为 `client_id` 发送。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_metadata_url: Option<String>,
    /// 设备码流程的 device_authorization_endpoint 覆盖；省略时从 well-known 元数据发现。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_authorization_url: Option<String>,
    /// 设备码流程的 token_endpoint 覆盖；省略时从 well-known 元数据发现。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_url: Option<String>,
    /// 设备码轮询间隔覆盖（毫秒）；省略时采用服务端 `interval`（默认 5000ms）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_poll_interval_ms: Option<u64>,
    /// 客户端密钥的凭据引用（禁止明文）。
    #[serde(default)]
    pub client_secret_ref: String,
    /// 请求的 scope 列表。
    #[serde(default)]
    pub scopes: Vec<String>,
    /// 可选的 RFC 8707 resource 指示符。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource: Option<String>,
    /// 认证流程；默认客户端凭据。
    #[serde(default)]
    pub flow: McpOAuthFlow,
    /// 授权码模式的环回重定向 URI；仅支持 `http://127.0.0.1:<port>/...` 或
    /// `http://localhost:<port>/...`，省略时绑定随机端口与 `/callback`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redirect_uri: Option<String>,
    /// 授权码模式是否尝试自动打开系统浏览器（默认 true）。
    #[serde(default = "default_oauth_open_browser")]
    pub open_browser: bool,
    /// 授权码模式等待回调的超时（毫秒）；省略时使用默认 300000。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub callback_timeout_ms: Option<u64>,
}

impl Default for McpOAuthConfig {
    fn default() -> Self {
        Self {
            client_id: String::new(),
            client_metadata_url: None,
            device_authorization_url: None,
            token_url: None,
            device_poll_interval_ms: None,
            client_secret_ref: String::new(),
            scopes: Vec::new(),
            resource: None,
            flow: McpOAuthFlow::ClientCredentials,
            redirect_uri: None,
            open_browser: default_oauth_open_browser(),
            callback_timeout_ms: None,
        }
    }
}

pub(super) fn validate_oauth(oauth: &McpOAuthConfig) -> Result<(), McpError> {
    if oauth.client_id.contains(['\r', '\n']) {
        return Err(McpError::InvalidConfig(
            "MCP OAuth client_id 不能包含换行".to_owned(),
        ));
    }
    if oauth.client_secret_ref.contains(['\r', '\n']) {
        return Err(McpError::InvalidConfig(
            "MCP OAuth client_secret_ref 不能包含换行".to_owned(),
        ));
    }
    match oauth.flow {
        McpOAuthFlow::ClientCredentials => validate_client_credentials(oauth)?,
        McpOAuthFlow::AuthorizationCode => validate_authorization_code(oauth)?,
        McpOAuthFlow::DeviceCode => validate_device_code(oauth)?,
    }
    if oauth
        .scopes
        .iter()
        .any(|scope| scope.trim().is_empty() || scope.contains(['\r', '\n']))
    {
        return Err(McpError::InvalidConfig(
            "MCP OAuth scope 不能为空或包含换行".to_owned(),
        ));
    }
    Ok(())
}

fn validate_client_credentials(oauth: &McpOAuthConfig) -> Result<(), McpError> {
    if oauth.client_id.trim().is_empty() {
        return Err(McpError::InvalidConfig(
            "MCP OAuth client_id 不能为空或包含换行".to_owned(),
        ));
    }
    if oauth.client_secret_ref.trim().is_empty() {
        return Err(McpError::InvalidConfig(
            "MCP OAuth client_secret_ref 不能为空".to_owned(),
        ));
    }
    Ok(())
}

fn validate_authorization_code(oauth: &McpOAuthConfig) -> Result<(), McpError> {
    if let Some(redirect_uri) = &oauth.redirect_uri {
        validate_loopback_redirect_uri(redirect_uri)?;
    }
    if let Some(metadata_url) = &oauth.client_metadata_url {
        validate_metadata_url(metadata_url)?;
    }
    validate_callback_timeout(oauth.callback_timeout_ms)
}

fn validate_device_code(oauth: &McpOAuthConfig) -> Result<(), McpError> {
    if oauth.client_id.trim().is_empty() && oauth.client_metadata_url.is_none() {
        return Err(McpError::InvalidConfig(
            "MCP OAuth 设备码流程需要 client_id 或 client_metadata_url".to_owned(),
        ));
    }
    if let Some(metadata_url) = &oauth.client_metadata_url {
        validate_metadata_url(metadata_url)?;
    }
    for (name, url) in [
        ("device_authorization_url", &oauth.device_authorization_url),
        ("token_url", &oauth.token_url),
    ] {
        if let Some(url) = url {
            validate_oauth_endpoint(name, url)?;
        }
    }
    if let Some(interval) = oauth.device_poll_interval_ms
        && !(MIN_MCP_DEVICE_POLL_INTERVAL_MS..=MAX_MCP_DEVICE_POLL_INTERVAL_MS).contains(&interval)
    {
        return Err(McpError::InvalidConfig(format!(
            "MCP OAuth device_poll_interval_ms 必须在 {MIN_MCP_DEVICE_POLL_INTERVAL_MS}..={MAX_MCP_DEVICE_POLL_INTERVAL_MS} 之间"
        )));
    }
    validate_callback_timeout(oauth.callback_timeout_ms)
}

fn validate_callback_timeout(timeout_ms: Option<u64>) -> Result<(), McpError> {
    if let Some(timeout_ms) = timeout_ms
        && !(MIN_MCP_OAUTH_CALLBACK_TIMEOUT_MS..=MAX_MCP_OAUTH_CALLBACK_TIMEOUT_MS)
            .contains(&timeout_ms)
    {
        return Err(McpError::InvalidConfig(format!(
            "MCP OAuth callback_timeout_ms 必须在 {MIN_MCP_OAUTH_CALLBACK_TIMEOUT_MS}..={MAX_MCP_OAUTH_CALLBACK_TIMEOUT_MS} 之间"
        )));
    }
    Ok(())
}

fn validate_metadata_url(url: &str) -> Result<(), McpError> {
    let parsed = reqwest::Url::parse(url).map_err(|error| {
        McpError::InvalidConfig(format!("MCP OAuth client_metadata_url 非法：{error}"))
    })?;
    if parsed.scheme() != "https"
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.fragment().is_some()
    {
        return Err(McpError::InvalidConfig(
            "MCP OAuth client_metadata_url 必须是 https URL 且不含用户信息/片段".to_owned(),
        ));
    }
    Ok(())
}

fn validate_oauth_endpoint(name: &str, url: &str) -> Result<(), McpError> {
    let parsed = reqwest::Url::parse(url)
        .map_err(|error| McpError::InvalidConfig(format!("MCP OAuth {name} 非法：{error}")))?;
    if !(parsed.scheme() == "https"
        || (parsed.scheme() == "http"
            && parsed
                .host_str()
                .is_some_and(|host| host == "127.0.0.1" || host == "localhost")))
    {
        return Err(McpError::InvalidConfig(format!(
            "MCP OAuth {name} 必须为 https 或本机 http URL"
        )));
    }
    Ok(())
}

fn validate_loopback_redirect_uri(redirect_uri: &str) -> Result<(), McpError> {
    let parsed = reqwest::Url::parse(redirect_uri).map_err(|error| {
        McpError::InvalidConfig(format!("MCP OAuth redirect_uri 非法：{error}"))
    })?;
    let host = parsed.host_str().unwrap_or_default();
    if parsed.scheme() != "http"
        || !(host == "127.0.0.1" || host == "localhost")
        || parsed.port().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.fragment().is_some()
    {
        return Err(McpError::InvalidConfig(
            "MCP OAuth redirect_uri 仅支持 http://127.0.0.1:<port>/... 或 http://localhost:<port>/..."
                .to_owned(),
        ));
    }
    Ok(())
}

pub(crate) fn oauth_callback_timeout_ms(oauth: &McpOAuthConfig) -> u64 {
    oauth
        .callback_timeout_ms
        .unwrap_or(DEFAULT_MCP_OAUTH_CALLBACK_TIMEOUT_MS)
}
