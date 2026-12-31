//! MCP 服务器配置、协议模式与校验逻辑。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::constants::{
    DEFAULT_MCP_OAUTH_CALLBACK_TIMEOUT_MS, DEFAULT_MCP_REQUEST_TIMEOUT_MS,
    MAX_MCP_OAUTH_CALLBACK_TIMEOUT_MS, MIN_MCP_OAUTH_CALLBACK_TIMEOUT_MS,
    SERVER_NAME_ALLOWED_EXTRA,
};
use super::error::McpError;

fn default_enabled() -> bool {
    true
}

fn default_request_timeout_ms() -> u64 {
    DEFAULT_MCP_REQUEST_TIMEOUT_MS
}

fn default_tasks_capability() -> bool {
    true
}

/// 客户端向 MCP 服务器声明的可选能力。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct McpClientCapabilities {
    /// 是否声明并允许服务端 Sampling 请求（默认关闭）。
    pub sampling: bool,
    /// 是否声明并允许服务端 Elicitation 请求（默认关闭）。
    pub elicitation: bool,
    /// 是否声明 SEP-2663 Tasks 扩展（默认开启）。
    #[serde(default = "default_tasks_capability")]
    pub tasks: bool,
}

impl Default for McpClientCapabilities {
    fn default() -> Self {
        Self {
            sampling: false,
            elicitation: false,
            tasks: default_tasks_capability(),
        }
    }
}

/// Streamable HTTP 的 OAuth 认证流程。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum McpOAuthFlow {
    /// 客户端凭据模式（SEP-1046，无人工交互）。
    #[default]
    ClientCredentials,
    /// 授权码 + PKCE + 环回回调（人工在浏览器完成授权）。
    AuthorizationCode,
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
    /// 客户端密钥的凭据引用（禁止明文）。
    #[serde(default)]
    pub client_secret_ref: String,
    /// 请求的 scope 列表。
    #[serde(default)]
    pub scopes: Vec<String>,
    /// 可选的 RFC 8707 resource 指示符。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource: Option<String>,
    /// 认证流程；默认客户端凭据以兼容既有配置。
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

/// MCP 握手/协议选择模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum McpHandshakeMode {
    /// 自动：优先 `server/discover`（2026-07-28），旧服务器回退 `initialize`（2025-11-25）。
    #[default]
    Auto,
    /// 仅使用无状态 2026-07-28 协议（`server/discover`）。
    Modern,
    /// 仅使用 Legacy 协议（`initialize` 握手）。
    Legacy,
}

/// MCP 传输配置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum McpTransportConfig {
    /// 通过本地子进程 stdio 通信（换行分隔 JSON-RPC）。
    Stdio {
        /// 可执行文件。
        command: String,
        /// 参数列表。
        #[serde(default)]
        args: Vec<String>,
        /// 附加环境变量（敏感值应由进程环境或凭据提供者管理）。
        #[serde(default)]
        env: BTreeMap<String, String>,
        /// 可选工作目录。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
    },
    /// 通过 Streamable HTTP 通信（同时支持 Legacy 会话与 2026-07-28 无状态）。
    StreamableHttp {
        /// 服务器端点 URL（仅 http/https）。
        url: String,
        /// 附加静态请求头。
        #[serde(default)]
        headers: BTreeMap<String, String>,
        /// 可选凭据引用（如 `credential:env/MCP_TOKEN`），禁止明文。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        credential_ref: Option<String>,
        /// 凭据注入的请求头名称（默认 `Authorization`）。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        credential_header: Option<String>,
        /// 凭据前缀（默认 `Bearer `）。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        credential_prefix: Option<String>,
        /// 可选的 OAuth 客户端凭据配置；存在时由 rmcp 管理令牌获取与刷新。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        oauth: Option<McpOAuthConfig>,
    },
}

/// 单个 MCP 服务器配置（存储在 `mcp.servers` 配置项中）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServerConfig {
    /// 服务器名称，用于工具命名空间与日志。
    pub name: String,
    /// 是否启用。
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    /// 传输配置。
    #[serde(flatten)]
    pub transport: McpTransportConfig,
    /// 协议模式。
    #[serde(default)]
    pub handshake: McpHandshakeMode,
    /// 单次请求与握手超时毫秒数。
    #[serde(default = "default_request_timeout_ms")]
    pub request_timeout_ms: u64,
    /// 客户端能力声明；默认仅启用 Tasks，Sampling/Elicitation 需显式 opt-in。
    #[serde(default)]
    pub client_capabilities: McpClientCapabilities,
}

impl McpServerConfig {
    /// 校验配置合法性。
    pub fn validate(&self) -> Result<(), McpError> {
        validate_name(&self.name)?;
        if self.request_timeout_ms == 0 {
            return Err(McpError::InvalidConfig(
                "MCP request_timeout_ms 必须大于 0".to_owned(),
            ));
        }
        match &self.transport {
            McpTransportConfig::Stdio { command, .. } => validate_stdio(command),
            McpTransportConfig::StreamableHttp {
                url,
                headers,
                credential_ref,
                credential_header,
                credential_prefix,
                oauth,
            } => validate_http(
                url,
                headers,
                credential_ref.as_deref(),
                credential_header.as_deref(),
                credential_prefix.as_deref(),
                oauth.as_ref(),
            ),
        }
    }
}

fn validate_name(name: &str) -> Result<(), McpError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(McpError::InvalidConfig("MCP 服务器名称不能为空".to_owned()));
    }
    if !name.chars().all(|character| {
        character.is_ascii_alphanumeric() || SERVER_NAME_ALLOWED_EXTRA.contains(&character)
    }) {
        return Err(McpError::InvalidConfig(format!(
            "MCP 服务器名称仅允许字母、数字、下划线与连字符：{name}"
        )));
    }
    Ok(())
}

fn validate_stdio(command: &str) -> Result<(), McpError> {
    if command.trim().is_empty() {
        return Err(McpError::InvalidConfig(
            "MCP stdio command 不能为空".to_owned(),
        ));
    }
    Ok(())
}

fn validate_http(
    url: &str,
    headers: &BTreeMap<String, String>,
    credential_ref: Option<&str>,
    credential_header: Option<&str>,
    credential_prefix: Option<&str>,
    oauth: Option<&McpOAuthConfig>,
) -> Result<(), McpError> {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(McpError::InvalidConfig(format!(
            "MCP Streamable HTTP URL 仅支持 http/https：{url}"
        )));
    }
    for (header, value) in headers {
        if header.trim().is_empty() || value.contains(['\r', '\n']) {
            return Err(McpError::InvalidConfig(format!(
                "MCP HTTP 请求头非法：{header}"
            )));
        }
    }
    if credential_ref.is_some_and(|reference| reference.trim().is_empty()) {
        return Err(McpError::InvalidConfig(
            "MCP credential_ref 不能为空字符串".to_owned(),
        ));
    }
    if credential_header.is_some_and(|header| header.trim().is_empty()) {
        return Err(McpError::InvalidConfig(
            "MCP credential_header 不能为空".to_owned(),
        ));
    }
    if credential_prefix.is_some_and(|prefix| prefix.contains(['\r', '\n'])) {
        return Err(McpError::InvalidConfig(
            "MCP credential_prefix 不能包含换行".to_owned(),
        ));
    }
    if let Some(oauth) = oauth {
        validate_oauth(oauth)?;
    }
    Ok(())
}

fn validate_oauth(oauth: &McpOAuthConfig) -> Result<(), McpError> {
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
        McpOAuthFlow::ClientCredentials => {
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
        }
        McpOAuthFlow::AuthorizationCode => {
            if let Some(redirect_uri) = &oauth.redirect_uri {
                validate_loopback_redirect_uri(redirect_uri)?;
            }
            if let Some(timeout_ms) = oauth.callback_timeout_ms
                && !(MIN_MCP_OAUTH_CALLBACK_TIMEOUT_MS..=MAX_MCP_OAUTH_CALLBACK_TIMEOUT_MS)
                    .contains(&timeout_ms)
            {
                return Err(McpError::InvalidConfig(format!(
                    "MCP OAuth callback_timeout_ms 必须在 {MIN_MCP_OAUTH_CALLBACK_TIMEOUT_MS}..={MAX_MCP_OAUTH_CALLBACK_TIMEOUT_MS} 之间"
                )));
            }
        }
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
