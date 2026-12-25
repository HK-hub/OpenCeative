//! 基于官方 `rmcp` SDK 的 MCP 客户端适配层。
//!
//! 协议握手、2026-07-28 无状态元数据/标准 HTTP 头/会话恢复、SSE 解析、MRTR 多轮
//! 输入等均由 `rmcp` 提供；本模块只负责：
//! - 将数据库配置映射为 rmcp 传输与生命周期模式；
//! - 会话缓存、连接失效后的惰性重连、工具发现缓存；
//! - 将 rmcp 模型转换为本项目 `McpToolDescriptor`/`McpToolCallResult` 与 `McpError`；
//! - 通过 [`McpSessionFactory`] 保留测试注入边界。

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use http::{HeaderName, HeaderValue};
use rmcp::model::{
    CallToolRequestParams, CallToolResult, ClientCapabilities, ClientConfig, Implementation,
    ProtocolVersion, Tool as RmcpTool,
};
use rmcp::service::{
    ClientInitializeError, ClientLifecycleMode, ClientServiceExt, RoleClient, RunningService,
    ServiceError,
};
use rmcp::transport::TokioChildProcess;
use rmcp::transport::streamable_http_client::{
    StreamableHttpClientTransport, StreamableHttpClientTransportConfig,
};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, BufReader};
use tokio::process::Command;
use tokio::sync::Mutex as AsyncMutex;

use crate::harness::credentials::{CompositeCredentialProvider, CredentialProvider};
use crate::harness::execution::CancelToken;
use crate::harness::tools::ToolRegistry;

use super::{
    DEFAULT_CREDENTIAL_HEADER, DEFAULT_CREDENTIAL_PREFIX, MAX_MCP_TOOL_PAGES,
    MCP_MAX_MESSAGE_BYTES, McpError, McpFuture, McpHandshakeMode, McpServerConfig, McpToolAdapter,
    McpTransportConfig, mcp_tool_name,
};
/// 最小请求超时（毫秒）：配置为 0 时按 1ms 处理，避免立即超时。
const MIN_REQUEST_TIMEOUT_MS: u64 = 1;
/// 关闭会话清理时至少等待的超时时间（毫秒）。
const MIN_CLOSE_TIMEOUT_MS: u64 = 1_000;

/// MCP 协议代际。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpProtocolEra {
    /// Legacy 握手协议（≤ 2025-11-25）。
    Legacy,
    /// 无状态 2026-07-28 协议。
    Stateless2026,
}

/// 协商完成后的连接信息。
#[derive(Debug, Clone, PartialEq)]
pub struct McpConnectionInfo {
    /// 协议代际。
    pub era: McpProtocolEra,
    /// 协商后的协议版本字符串。
    pub protocol_version: String,
    /// 服务器能力声明。
    pub server_capabilities: Value,
    /// 服务器信息（`name`/`version` 等）。
    pub server_info: Value,
    /// 服务器指令文本。
    pub instructions: Option<String>,
}

/// MCP 提供的工具描述。
#[derive(Debug, Clone, PartialEq)]
pub struct McpToolDescriptor {
    /// 服务器内工具原名。
    pub name: String,
    /// 工具描述。
    pub description: String,
    /// 参数 JSON Schema。
    pub input_schema: Value,
}

/// 一次 MCP 工具调用结果。
#[derive(Debug, Clone, PartialEq)]
pub struct McpToolCallResult {
    /// 合并后的文本内容或结构化内容 JSON。
    pub content: String,
    /// 服务器是否标记调用失败。
    pub is_error: bool,
    /// 原始响应，便于诊断与审计。
    pub raw: Value,
}

/// 会话连接参数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpSessionOptions {
    /// 协议模式。
    pub handshake: McpHandshakeMode,
    /// 客户端名称。
    pub client_name: String,
    /// 客户端版本。
    pub client_version: String,
    /// 握手与请求超时（毫秒）。
    pub timeout_ms: u64,
}

/// 已建立的 MCP 会话端口（隐藏 rmcp 具体类型，便于测试替换）。
pub trait McpSession: Send + Sync {
    /// 返回协商后的连接信息。
    fn info(&self) -> McpConnectionInfo;
    /// 发现全部工具（SDK 内自动处理分页与上限）。
    fn list_tools(&self) -> McpFuture<'_, Result<Vec<McpToolDescriptor>, McpError>>;
    /// 调用工具；支持取消、超时与 MRTR 多轮输入。
    fn call_tool(
        &self,
        tool_name: String,
        arguments: Value,
        cancel: CancelToken,
    ) -> McpFuture<'_, Result<McpToolCallResult, McpError>>;
    /// 关闭会话并释放子进程/HTTP 连接。
    fn close(&self) -> McpFuture<'_, Result<(), McpError>>;
}

/// 会话工厂端口：按服务器配置建立 [`McpSession`]。
pub trait McpSessionFactory: Send + Sync {
    /// 建立到指定服务器的会话。
    fn connect(
        &self,
        config: &McpServerConfig,
    ) -> McpFuture<'_, Result<Arc<dyn McpSession>, McpError>>;
}

/// 基于 rmcp `RunningService` 的 MCP 会话实现。
pub struct RmcpSession {
    service: AsyncMutex<Option<RunningService<RoleClient, ClientConfig>>>,
    info: McpConnectionInfo,
    timeout_ms: u64,
}

impl RmcpSession {
    /// 通过任意异步读写流建立会话（测试双工流或自定义传输）。
    pub async fn connect_io<R, W>(
        read: R,
        write: W,
        options: McpSessionOptions,
    ) -> Result<Self, McpError>
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        Self::connect_transport((read, write), options).await
    }

    pub(crate) async fn connect_transport<T, E, A>(
        transport: T,
        options: McpSessionOptions,
    ) -> Result<Self, McpError>
    where
        T: rmcp::transport::IntoTransport<RoleClient, E, A>,
        E: std::error::Error + Send + Sync + 'static,
    {
        let timeout_ms = options.timeout_ms.max(MIN_REQUEST_TIMEOUT_MS);
        let client_config = build_client_config(&options);
        let lifecycle = lifecycle_mode(options.handshake);
        let serve = client_config.serve_with_lifecycle(transport, lifecycle);
        let service = tokio::time::timeout(Duration::from_millis(timeout_ms), serve)
            .await
            .map_err(|_| McpError::Timeout(timeout_ms))?
            .map_err(map_initialize_error)?;
        let info = connection_info_from_service(&service, options.handshake);
        Ok(Self {
            service: AsyncMutex::new(Some(service)),
            info,
            timeout_ms,
        })
    }
}

impl McpSession for RmcpSession {
    fn info(&self) -> McpConnectionInfo {
        self.info.clone()
    }

    fn list_tools(&self) -> McpFuture<'_, Result<Vec<McpToolDescriptor>, McpError>> {
        Box::pin(async move {
            let guard = self.service.lock().await;
            let service = guard
                .as_ref()
                .ok_or_else(|| McpError::Transport("MCP 会话已关闭".to_owned()))?;
            let timeout_ms = self.timeout_ms;
            let merged = tokio::time::timeout(
                Duration::from_millis(timeout_ms),
                service
                    .peer()
                    .list_all_tools_with_max_pages(MAX_MCP_TOOL_PAGES),
            )
            .await
            .map_err(|_| McpError::Timeout(timeout_ms))?
            .map_err(map_service_error)?;
            let mut descriptors = Vec::with_capacity(merged.items.len());
            for tool in merged.items {
                descriptors.push(descriptor_from_rmcp(tool)?);
            }
            Ok(descriptors)
        })
    }

    fn call_tool(
        &self,
        tool_name: String,
        arguments: Value,
        cancel: CancelToken,
    ) -> McpFuture<'_, Result<McpToolCallResult, McpError>> {
        Box::pin(async move {
            if *cancel.borrow() {
                return Err(McpError::Cancelled);
            }
            let arguments = match arguments {
                Value::Object(map) => Some(map),
                Value::Null => None,
                _ => {
                    return Err(McpError::Protocol(
                        "MCP 工具参数必须是 JSON 对象".to_owned(),
                    ));
                }
            };
            let mut params = CallToolRequestParams::new(tool_name);
            params.arguments = arguments;
            let guard = self.service.lock().await;
            let service = guard
                .as_ref()
                .ok_or_else(|| McpError::Transport("MCP 会话已关闭".to_owned()))?;
            let timeout_ms = self.timeout_ms;
            let mut cancel_watch = cancel.clone();
            let call = service.call_tool(params);
            let result = tokio::select! {
                _ = cancel_watch.changed() => return Err(McpError::Cancelled),
                result = tokio::time::timeout(Duration::from_millis(timeout_ms), call) => {
                    match result {
                        Err(_) => Err(McpError::Timeout(timeout_ms)),
                        Ok(Ok(result)) => Ok(result),
                        Ok(Err(error)) => Err(map_service_error(error)),
                    }
                }
            }?;
            parse_call_result(result)
        })
    }

    fn close(&self) -> McpFuture<'_, Result<(), McpError>> {
        Box::pin(async move {
            let service = self.service.lock().await.take();
            if let Some(mut service) = service {
                let _ = tokio::time::timeout(
                    Duration::from_millis(self.timeout_ms.max(MIN_CLOSE_TIMEOUT_MS)),
                    service.close(),
                )
                .await;
            }
            Ok(())
        })
    }
}

/// 默认会话工厂：创建 rmcp stdio 子进程或 Streamable HTTP 传输，并解析凭据引用。
pub struct RmcpSessionFactory {
    credentials: Arc<dyn CredentialProvider>,
    client_name: String,
    client_version: String,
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
        }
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
        }
    }

    async fn connect_stdio(
        &self,
        command: &str,
        args: &[String],
        env: &BTreeMap<String, String>,
        cwd: Option<&str>,
        options: McpSessionOptions,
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
        if let Some(stderr) = stderr {
            tokio::spawn(async move {
                let mut lines = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    tracing::debug!(target: "opencreative::mcp", %line, "MCP 服务器 stderr");
                }
            });
        }
        let session = RmcpSession::connect_transport(transport, options).await?;
        Ok(Arc::new(session))
    }

    async fn connect_streamable_http(
        &self,
        url: &str,
        headers: &BTreeMap<String, String>,
        credential_ref: Option<&str>,
        credential_header: Option<&str>,
        credential_prefix: Option<&str>,
        options: McpSessionOptions,
    ) -> Result<Arc<dyn McpSession>, McpError> {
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
        let mut transport_config = StreamableHttpClientTransportConfig::with_uri(url.to_owned())
            .max_sse_event_size(MCP_MAX_MESSAGE_BYTES)
            .max_json_response_size(MCP_MAX_MESSAGE_BYTES);
        if let Some(reference) = credential_ref {
            let secret = self
                .credentials
                .resolve(reference)
                .map_err(|error| McpError::Auth(error.to_string()))?;
            let header = credential_header.unwrap_or(DEFAULT_CREDENTIAL_HEADER);
            let prefix = credential_prefix.unwrap_or(DEFAULT_CREDENTIAL_PREFIX);
            if header.eq_ignore_ascii_case("authorization") && prefix == DEFAULT_CREDENTIAL_PREFIX {
                transport_config = transport_config.auth_header(secret.expose_secret().to_owned());
            } else {
                let header_name = HeaderName::from_bytes(header.as_bytes()).map_err(|error| {
                    McpError::InvalidConfig(format!("非法凭据头名称 {header}：{error}"))
                })?;
                let value = format!("{prefix}{}", secret.expose_secret());
                let header_value = HeaderValue::from_str(&value)
                    .map_err(|error| McpError::InvalidConfig(format!("非法凭据头内容：{error}")))?;
                custom_headers.insert(header_name, header_value);
            }
        }
        if !custom_headers.is_empty() {
            transport_config = transport_config.custom_headers(custom_headers);
        }
        let transport = StreamableHttpClientTransport::from_config(transport_config);
        let session = RmcpSession::connect_transport(transport, options).await?;
        Ok(Arc::new(session))
    }
}

impl McpSessionFactory for RmcpSessionFactory {
    fn connect(
        &self,
        config: &McpServerConfig,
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
                    self.connect_stdio(command, args, env, cwd.as_deref(), options)
                        .await
                }
                McpTransportConfig::StreamableHttp {
                    url,
                    headers,
                    credential_ref,
                    credential_header,
                    credential_prefix,
                } => {
                    self.connect_streamable_http(
                        url,
                        headers,
                        credential_ref.as_deref(),
                        credential_header.as_deref(),
                        credential_prefix.as_deref(),
                        options,
                    )
                    .await
                }
            }
        })
    }
}

/// MCP 客户端管理端口。
pub trait McpClientManager: Send + Sync {
    /// 确保指定服务器已建立连接与协议协商。
    fn ensure_connected(&self, server: &str) -> McpFuture<'_, Result<(), McpError>>;
    /// 列出服务器工具（带缓存）。
    fn list_tools(&self, server: &str) -> McpFuture<'_, Result<Vec<McpToolDescriptor>, McpError>>;
    /// 调用服务器工具。
    fn call_tool(
        &self,
        server: &str,
        tool_name: &str,
        arguments: Value,
        cancel: CancelToken,
    ) -> McpFuture<'_, Result<McpToolCallResult, McpError>>;
    /// 清空工具缓存并重新发现。
    fn refresh_tools(
        &self,
        server: &str,
    ) -> McpFuture<'_, Result<Vec<McpToolDescriptor>, McpError>>;
}

/// 默认 MCP 客户端管理器：会话缓存、工具缓存与惰性重连。
pub struct DefaultMcpClientManager {
    servers: BTreeMap<String, McpServerConfig>,
    factory: Arc<dyn McpSessionFactory>,
    sessions: AsyncMutex<HashMap<String, Arc<dyn McpSession>>>,
    tools: AsyncMutex<HashMap<String, Vec<McpToolDescriptor>>>,
}

impl DefaultMcpClientManager {
    /// 使用服务器配置与会话工厂创建管理器。
    pub fn new(
        servers: Vec<McpServerConfig>,
        factory: Arc<dyn McpSessionFactory>,
    ) -> Result<Self, McpError> {
        let mut server_map = BTreeMap::new();
        for config in servers {
            if !config.enabled {
                continue;
            }
            config.validate()?;
            if server_map.insert(config.name.clone(), config).is_some() {
                return Err(McpError::InvalidConfig("MCP 服务器名称重复".to_owned()));
            }
        }
        Ok(Self {
            servers: server_map,
            factory,
            sessions: AsyncMutex::new(HashMap::new()),
            tools: AsyncMutex::new(HashMap::new()),
        })
    }

    /// 返回已协商的连接信息（未连接时为 `None`）。
    pub async fn connection_info(&self, server: &str) -> Option<McpConnectionInfo> {
        self.sessions
            .lock()
            .await
            .get(server)
            .map(|session| session.info())
    }

    /// 主动关闭指定服务器的会话并清理工具缓存。
    pub async fn close_server(&self, server: &str) {
        self.drop_session(server).await;
    }

    async fn ensure_connected_impl(&self, server: &str) -> Result<(), McpError> {
        let config = self
            .servers
            .get(server)
            .ok_or_else(|| McpError::NotConnected(server.to_owned()))?;
        let mut sessions = self.sessions.lock().await;
        if sessions.contains_key(server) {
            return Ok(());
        }
        let session = self.factory.connect(config).await?;
        sessions.insert(server.to_owned(), session);
        self.tools.lock().await.remove(server);
        Ok(())
    }

    async fn session(&self, server: &str) -> Result<Arc<dyn McpSession>, McpError> {
        if let Some(session) = self.sessions.lock().await.get(server) {
            return Ok(Arc::clone(session));
        }
        self.ensure_connected_impl(server).await?;
        self.sessions
            .lock()
            .await
            .get(server)
            .cloned()
            .ok_or_else(|| McpError::NotConnected(server.to_owned()))
    }

    async fn drop_session(&self, server: &str) {
        let session = self.sessions.lock().await.remove(server);
        if let Some(session) = session {
            let _ = session.close().await;
        }
        self.tools.lock().await.remove(server);
    }

    async fn list_tools_impl(&self, server: &str) -> Result<Vec<McpToolDescriptor>, McpError> {
        self.ensure_connected_impl(server).await?;
        if let Some(cached) = self.tools.lock().await.get(server) {
            return Ok(cached.clone());
        }
        let session = self.session(server).await?;
        let tools = match session.list_tools().await {
            Ok(tools) => tools,
            Err(McpError::Transport(_)) => {
                // 连接层失效（服务器崩溃/重启）时丢弃旧会话并重连一次。
                self.drop_session(server).await;
                let session = self.session(server).await?;
                session.list_tools().await?
            }
            Err(error) => return Err(error),
        };
        self.tools
            .lock()
            .await
            .insert(server.to_owned(), tools.clone());
        Ok(tools)
    }
}

impl McpClientManager for DefaultMcpClientManager {
    fn ensure_connected(&self, server: &str) -> McpFuture<'_, Result<(), McpError>> {
        let server = server.to_owned();
        Box::pin(async move { self.ensure_connected_impl(&server).await })
    }

    fn list_tools(&self, server: &str) -> McpFuture<'_, Result<Vec<McpToolDescriptor>, McpError>> {
        let server = server.to_owned();
        Box::pin(async move { self.list_tools_impl(&server).await })
    }

    fn call_tool(
        &self,
        server: &str,
        tool_name: &str,
        arguments: Value,
        cancel: CancelToken,
    ) -> McpFuture<'_, Result<McpToolCallResult, McpError>> {
        let server = server.to_owned();
        let tool_name = tool_name.to_owned();
        Box::pin(async move {
            let session = self.session(&server).await?;
            let result = session.call_tool(tool_name, arguments, cancel).await;
            if matches!(result, Err(McpError::Transport(_))) {
                // 非幂等工具调用失败后不做自动重试，仅清理会话，下一次调用重新建立。
                self.drop_session(&server).await;
            }
            result
        })
    }

    fn refresh_tools(
        &self,
        server: &str,
    ) -> McpFuture<'_, Result<Vec<McpToolDescriptor>, McpError>> {
        let server = server.to_owned();
        Box::pin(async move {
            self.tools.lock().await.remove(&server);
            self.list_tools_impl(&server).await
        })
    }
}

fn build_client_config(options: &McpSessionOptions) -> ClientConfig {
    let protocol_version = match options.handshake {
        McpHandshakeMode::Legacy => ProtocolVersion::LATEST_WITH_INITIALIZE,
        McpHandshakeMode::Auto | McpHandshakeMode::Modern => ProtocolVersion::V_2026_07_28,
    };
    ClientConfig::new(
        ClientCapabilities::default(),
        Implementation::new(options.client_name.clone(), options.client_version.clone()),
    )
    .with_protocol_version(protocol_version)
}

fn lifecycle_mode(mode: McpHandshakeMode) -> ClientLifecycleMode {
    match mode {
        McpHandshakeMode::Legacy => ClientLifecycleMode::Initialize,
        McpHandshakeMode::Modern => ClientLifecycleMode::Discover {
            preferred_versions: vec![ProtocolVersion::V_2026_07_28],
        },
        McpHandshakeMode::Auto => ClientLifecycleMode::Auto {
            preferred_versions: vec![ProtocolVersion::V_2026_07_28],
            legacy_version: Some(ProtocolVersion::LATEST_WITH_INITIALIZE),
        },
    }
}

fn connection_info_from_service(
    service: &RunningService<RoleClient, ClientConfig>,
    mode: McpHandshakeMode,
) -> McpConnectionInfo {
    let peer_info = service.peer_info();
    let protocol_version = peer_info
        .as_ref()
        .map(|info| info.protocol_version.clone())
        .unwrap_or_else(|| match mode {
            McpHandshakeMode::Legacy => ProtocolVersion::LATEST_WITH_INITIALIZE,
            McpHandshakeMode::Auto | McpHandshakeMode::Modern => ProtocolVersion::V_2026_07_28,
        });
    let era = if protocol_version.has_initialize() {
        McpProtocolEra::Legacy
    } else {
        McpProtocolEra::Stateless2026
    };
    let server_capabilities = peer_info
        .as_ref()
        .and_then(|info| serde_json::to_value(&info.capabilities).ok())
        .unwrap_or(Value::Null);
    let server_info = peer_info
        .as_ref()
        .and_then(|info| serde_json::to_value(&info.server_info).ok())
        .unwrap_or(Value::Null);
    let instructions = peer_info
        .as_ref()
        .and_then(|info| info.instructions.clone());
    McpConnectionInfo {
        era,
        protocol_version: protocol_version.as_str().to_owned(),
        server_capabilities,
        server_info,
        instructions,
    }
}

fn descriptor_from_rmcp(tool: RmcpTool) -> Result<McpToolDescriptor, McpError> {
    let name = tool.name.trim().to_owned();
    if name.is_empty() {
        return Err(McpError::Protocol(
            "MCP tools/list 返回了空名称工具".to_owned(),
        ));
    }
    let description = tool.description.map(Cow::into_owned).unwrap_or_default();
    let input_schema = Value::Object((*tool.input_schema).clone());
    Ok(McpToolDescriptor {
        name,
        description,
        input_schema,
    })
}

fn parse_call_result(result: CallToolResult) -> Result<McpToolCallResult, McpError> {
    let raw = serde_json::to_value(&result)
        .map_err(|error| McpError::Protocol(format!("序列化 MCP 工具结果失败：{error}")))?;
    let is_error = result.is_error.unwrap_or(false);
    let mut text_parts = Vec::new();
    if let Some(blocks) = raw.get("content").and_then(Value::as_array) {
        for block in blocks {
            match block.get("type").and_then(Value::as_str) {
                Some("text") => {
                    if let Some(text) = block.get("text").and_then(Value::as_str) {
                        text_parts.push(text.to_owned());
                    }
                }
                Some(other) => text_parts.push(format!("[{other} 内容]")),
                None => {}
            }
        }
    }
    let content = if text_parts.is_empty() {
        raw.get("structuredContent")
            .filter(|value| !value.is_null())
            .map(|value| serde_json::to_string_pretty(value).unwrap_or_default())
            .unwrap_or_else(|| raw.to_string())
    } else {
        text_parts.join("\n")
    };
    Ok(McpToolCallResult {
        content,
        is_error,
        raw,
    })
}

fn map_initialize_error(error: ClientInitializeError) -> McpError {
    match error {
        ClientInitializeError::JsonRpcError(data) => McpError::from_rpc(
            i64::from(data.code.0),
            data.message.to_string(),
            data.data.as_ref(),
        ),
        ClientInitializeError::NoCompatibleProtocolVersion {
            server_supported, ..
        } => McpError::UnsupportedProtocolVersion {
            supported: server_supported
                .iter()
                .map(|version| version.as_str().to_owned())
                .collect(),
        },
        ClientInitializeError::Cancelled => McpError::Cancelled,
        ClientInitializeError::ConnectionClosed(message) => McpError::Transport(message),
        ClientInitializeError::TransportError { error, context } => {
            McpError::Transport(format!("{context}: {error}"))
        }
        ClientInitializeError::LegacyFallbackFailed { discover, fallback } => {
            let mapped = map_initialize_error(*fallback);
            if matches!(
                mapped,
                McpError::Auth(_)
                    | McpError::HttpStatus { .. }
                    | McpError::UnsupportedProtocolVersion { .. }
                    | McpError::HeaderMismatch(_)
                    | McpError::MissingClientCapability(_)
            ) {
                mapped
            } else {
                let mapped_discover = map_initialize_error(*discover);
                match mapped_discover {
                    McpError::Auth(_) | McpError::HttpStatus { .. } => mapped_discover,
                    _ => mapped,
                }
            }
        }
        other => McpError::Protocol(other.to_string()),
    }
}

fn map_service_error(error: ServiceError) -> McpError {
    match error {
        ServiceError::McpError(data) => McpError::from_rpc(
            i64::from(data.code.0),
            data.message.to_string(),
            data.data.as_ref(),
        ),
        ServiceError::Cancelled { .. } => McpError::Cancelled,
        ServiceError::Timeout { timeout } => {
            McpError::Timeout(u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX))
        }
        ServiceError::TransportClosed => McpError::Transport("MCP 连接已关闭".to_owned()),
        ServiceError::TransportSend(error) => McpError::Transport(error.to_string()),
        ServiceError::ResponseTooLarge { max_line_length } => {
            McpError::Protocol(format!("MCP 响应超过 {max_line_length} 字节上限"))
        }
        other => McpError::Protocol(other.to_string()),
    }
}

/// 发现指定服务器工具并注册到统一工具注册表。
pub async fn register_mcp_tools(
    registry: &dyn ToolRegistry,
    manager: Arc<dyn McpClientManager>,
    servers: &[String],
) -> Result<Vec<String>, McpError> {
    let mut registered = Vec::new();
    for server in servers {
        let descriptors = manager.list_tools(server).await?;
        let mut seen_names = std::collections::BTreeSet::new();
        for descriptor in descriptors {
            let full_name = mcp_tool_name(server, &descriptor.name);
            if !seen_names.insert(full_name.clone()) || registry.get(&full_name).is_some() {
                return Err(McpError::ToolConflict(full_name));
            }
            let adapter = McpToolAdapter::new(
                server.clone(),
                descriptor,
                full_name.clone(),
                Arc::clone(&manager),
            );
            registry.register(Arc::new(adapter));
            registered.push(full_name);
        }
    }
    Ok(registered)
}
