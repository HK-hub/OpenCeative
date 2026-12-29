//! 默认 MCP 会话工厂：rmcp stdio 子进程与 Streamable HTTP 传输。

use std::collections::{BTreeMap, HashMap};
use std::process::Stdio;
use std::sync::Arc;

use http::{HeaderName, HeaderValue};
use rmcp::transport::TokioChildProcess;
use rmcp::transport::auth::{AuthClient, ClientCredentialsConfig, OAuthState};
use rmcp::transport::streamable_http_client::{
    StreamableHttpClientTransport, StreamableHttpClientTransportConfig,
};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

use crate::harness::credentials::{CompositeCredentialProvider, CredentialProvider, ExposeSecret};
use crate::harness::mcp::constants::{
    DEFAULT_CREDENTIAL_HEADER, DEFAULT_CREDENTIAL_PREFIX, MCP_MAX_MESSAGE_BYTES,
};
use crate::harness::mcp::{
    DenyMcpServerRequestHandler, McpCatalogChangeSink, McpError, McpFuture, McpOAuthConfig,
    McpServerConfig, McpServerRequestHandler, McpSettings, McpTransportConfig,
};

use super::ports::McpSession;
use super::ports::McpSessionFactory;
use super::session::RmcpSession;
use super::types::McpSessionOptions;

/// 默认会话工厂：创建 rmcp stdio 子进程或 Streamable HTTP 传输，并解析凭据引用。
pub struct RmcpSessionFactory {
    credentials: Arc<dyn CredentialProvider>,
    client_name: String,
    client_version: String,
    settings: McpSettings,
    server_requests: Arc<dyn McpServerRequestHandler>,
}

impl RmcpSessionFactory {
    /// 创建会话工厂。
    pub fn new(
        credentials: Arc<dyn CredentialProvider>,
        client_name: impl Into<String>,
        client_version: impl Into<String>,
    ) -> Self {
        Self {
            credentials,
            client_name: client_name.into(),
            client_version: client_version.into(),
            settings: McpSettings::default(),
            server_requests: Arc::new(DenyMcpServerRequestHandler),
        }
    }

    /// 设置 MCP 目录刷新、分页与资源读取配置。
    pub fn with_settings(mut self, settings: McpSettings) -> Self {
        self.settings = settings;
        self
    }

    /// 注入服务端主动请求处理器（Sampling/Elicitation）。
    pub fn with_server_requests(
        mut self,
        server_requests: Arc<dyn McpServerRequestHandler>,
    ) -> Self {
        self.server_requests = server_requests;
        self
    }

    /// 使用内置 env/file 凭据提供者创建工厂。
    pub fn builtin(client_name: impl Into<String>, client_version: impl Into<String>) -> Self {
        Self::new(
            Arc::new(CompositeCredentialProvider::builtin()),
            client_name,
            client_version,
        )
    }

    fn options(&self, config: &McpServerConfig) -> McpSessionOptions {
        McpSessionOptions {
            handshake: config.handshake,
            client_name: self.client_name.clone(),
            client_version: self.client_version.clone(),
            timeout_ms: config.request_timeout_ms,
            max_list_pages: self.settings.max_list_pages,
            resource_max_bytes: self.settings.resource_max_bytes,
            auto_refresh: self.settings.auto_refresh,
            client_capabilities: config.client_capabilities,
        }
    }

    async fn connect_stdio(
        &self,
        command: &str,
        args: &[String],
        env: &BTreeMap<String, String>,
        cwd: Option<&str>,
        options: McpSessionOptions,
        changes: Arc<dyn McpCatalogChangeSink>,
    ) -> Result<Arc<dyn McpSession>, McpError> {
        let mut process = Command::new(command);
        process.args(args);
        for (key, value) in env {
            process.env(key, value);
        }
        if let Some(cwd) = cwd {
            process.current_dir(cwd);
        }
        let (transport, stderr) = TokioChildProcess::builder(process)
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| {
                McpError::Transport(format!("启动 MCP 服务器 {command} 失败：{error}"))
            })?;
        spawn_stderr_logger(stderr);
        let session = RmcpSession::connect_transport(
            transport,
            options,
            changes,
            Arc::clone(&self.server_requests),
        )
        .await?;
        Ok(Arc::new(session))
    }

    async fn connect_streamable_http(
        &self,
        target: StreamableHttpTarget<'_>,
        options: McpSessionOptions,
        changes: Arc<dyn McpCatalogChangeSink>,
    ) -> Result<Arc<dyn McpSession>, McpError> {
        let custom_headers = build_custom_headers(target.headers)?;
        let transport_config = http_transport_config(
            target.url,
            custom_headers,
            self.credentials.as_ref(),
            target.credential_ref,
            target.credential_header,
            target.credential_prefix,
        )?;
        if let Some(oauth) = target.oauth {
            let secret = self
                .credentials
                .resolve(&oauth.client_secret_ref)
                .map_err(|error| McpError::Auth(error.to_string()))?;
            let mut state = OAuthState::new(target.url, None)
                .await
                .map_err(|error| McpError::Auth(error.to_string()))?;
            state
                .authenticate_client_credentials(ClientCredentialsConfig::ClientSecret {
                    client_id: oauth.client_id.clone(),
                    client_secret: secret.expose_secret().to_owned(),
                    scopes: oauth.scopes.clone(),
                    resource: oauth.resource.clone(),
                })
                .await
                .map_err(|error| McpError::Auth(error.to_string()))?;
            let manager = state
                .into_authorization_manager()
                .ok_or_else(|| McpError::Auth("OAuth 状态机未进入 Authorized".to_owned()))?;
            let client = rmcp_reqwest::Client::builder().build().map_err(|error| {
                McpError::Transport(format!("创建 OAuth HTTP 客户端失败：{error}"))
            })?;
            let transport = StreamableHttpClientTransport::with_client(
                AuthClient::new(client, manager),
                transport_config,
            );
            let session = RmcpSession::connect_transport(
                transport,
                options,
                changes,
                Arc::clone(&self.server_requests),
            )
            .await?;
            return Ok(Arc::new(session));
        }
        let transport = StreamableHttpClientTransport::from_config(transport_config);
        let session = RmcpSession::connect_transport(
            transport,
            options,
            changes,
            Arc::clone(&self.server_requests),
        )
        .await?;
        Ok(Arc::new(session))
    }
}

impl McpSessionFactory for RmcpSessionFactory {
    fn connect(
        &self,
        config: &McpServerConfig,
        changes: Arc<dyn McpCatalogChangeSink>,
    ) -> McpFuture<'_, Result<Arc<dyn McpSession>, McpError>> {
        let config = config.clone();
        Box::pin(async move {
            config.validate()?;
            let options = self.options(&config);
            match &config.transport {
                McpTransportConfig::Stdio {
                    command,
                    args,
                    env,
                    cwd,
                } => {
                    self.connect_stdio(command, args, env, cwd.as_deref(), options, changes)
                        .await
                }
                McpTransportConfig::StreamableHttp {
                    url,
                    headers,
                    credential_ref,
                    credential_header,
                    credential_prefix,
                    oauth,
                } => {
                    self.connect_streamable_http(
                        StreamableHttpTarget {
                            url,
                            headers,
                            credential_ref: credential_ref.as_deref(),
                            credential_header: credential_header.as_deref(),
                            credential_prefix: credential_prefix.as_deref(),
                            oauth: oauth.as_ref(),
                        },
                        options,
                        changes,
                    )
                    .await
                }
            }
        })
    }
}

struct StreamableHttpTarget<'a> {
    url: &'a str,
    headers: &'a BTreeMap<String, String>,
    credential_ref: Option<&'a str>,
    credential_header: Option<&'a str>,
    credential_prefix: Option<&'a str>,
    oauth: Option<&'a McpOAuthConfig>,
}

fn spawn_stderr_logger(stderr: Option<tokio::process::ChildStderr>) {
    if let Some(stderr) = stderr {
        tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                tracing::debug!(target: "opencreative::mcp", %line, "MCP 服务器 stderr");
            }
        });
    }
}

fn build_custom_headers(
    headers: &BTreeMap<String, String>,
) -> Result<HashMap<HeaderName, HeaderValue>, McpError> {
    let mut custom_headers = HashMap::new();
    for (name, value) in headers {
        let header_name = HeaderName::from_bytes(name.as_bytes()).map_err(|error| {
            McpError::InvalidConfig(format!("非法 MCP HTTP 请求头 {name}：{error}"))
        })?;
        let header_value = HeaderValue::from_str(value).map_err(|error| {
            McpError::InvalidConfig(format!("非法 MCP HTTP 请求头值 {name}：{error}"))
        })?;
        custom_headers.insert(header_name, header_value);
    }
    Ok(custom_headers)
}

fn http_transport_config(
    url: &str,
    mut custom_headers: HashMap<HeaderName, HeaderValue>,
    credentials: &dyn CredentialProvider,
    credential_ref: Option<&str>,
    credential_header: Option<&str>,
    credential_prefix: Option<&str>,
) -> Result<StreamableHttpClientTransportConfig, McpError> {
    let mut transport_config = StreamableHttpClientTransportConfig::with_uri(url.to_owned())
        .max_sse_event_size(MCP_MAX_MESSAGE_BYTES)
        .max_json_response_size(MCP_MAX_MESSAGE_BYTES);
    if let Some(reference) = credential_ref {
        apply_credential(
            &mut transport_config,
            &mut custom_headers,
            credentials,
            reference,
            credential_header,
            credential_prefix,
        )?;
    }
    if !custom_headers.is_empty() {
        transport_config = transport_config.custom_headers(custom_headers);
    }
    Ok(transport_config)
}

fn apply_credential(
    transport_config: &mut StreamableHttpClientTransportConfig,
    custom_headers: &mut HashMap<HeaderName, HeaderValue>,
    credentials: &dyn CredentialProvider,
    reference: &str,
    credential_header: Option<&str>,
    credential_prefix: Option<&str>,
) -> Result<(), McpError> {
    let secret = credentials
        .resolve(reference)
        .map_err(|error| McpError::Auth(error.to_string()))?;
    let header = credential_header.unwrap_or(DEFAULT_CREDENTIAL_HEADER);
    let prefix = credential_prefix.unwrap_or(DEFAULT_CREDENTIAL_PREFIX);
    if header.eq_ignore_ascii_case("authorization") && prefix == DEFAULT_CREDENTIAL_PREFIX {
        *transport_config = transport_config
            .clone()
            .auth_header(secret.expose_secret().to_owned());
        return Ok(());
    }
    let header_name = HeaderName::from_bytes(header.as_bytes())
        .map_err(|error| McpError::InvalidConfig(format!("非法凭据头名称 {header}：{error}")))?;
    let value = format!("{prefix}{}", secret.expose_secret());
    let header_value = HeaderValue::from_str(&value)
        .map_err(|error| McpError::InvalidConfig(format!("非法凭据头内容：{error}")))?;
    custom_headers.insert(header_name, header_value);
    Ok(())
}
