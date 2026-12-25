//! 基于 rmcp `RunningService` 的 MCP 会话实现。

use std::time::Duration;

use rmcp::model::{CallToolRequestParams, ClientConfig};
use rmcp::service::{ClientServiceExt, RoleClient, RunningService};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::Mutex as AsyncMutex;

use crate::harness::execution::CancelToken;
use crate::harness::mcp::{MAX_MCP_TOOL_PAGES, McpError, McpFuture};

use super::mapping::{
    build_client_config, connection_info_from_service, descriptor_from_rmcp, lifecycle_mode,
    map_initialize_error, map_service_error, parse_call_result,
};
use super::ports::McpSession;
use super::types::{McpConnectionInfo, McpSessionOptions, McpToolCallResult, McpToolDescriptor};

/// 最小请求超时（毫秒）：配置为 0 时按 1ms 处理，避免立即超时。
const MIN_REQUEST_TIMEOUT_MS: u64 = 1;
/// 关闭会话清理时至少等待的超时时间（毫秒）。
const MIN_CLOSE_TIMEOUT_MS: u64 = 1_000;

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

    fn service_error() -> McpError {
        McpError::Transport("MCP 会话已关闭".to_owned())
    }
}

impl McpSession for RmcpSession {
    fn info(&self) -> McpConnectionInfo {
        self.info.clone()
    }

    fn list_tools(&self) -> McpFuture<'_, Result<Vec<McpToolDescriptor>, McpError>> {
        Box::pin(async move {
            let guard = self.service.lock().await;
            let service = guard.as_ref().ok_or_else(Self::service_error)?;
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
            let service = guard.as_ref().ok_or_else(Self::service_error)?;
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
