//! 基于 rmcp `RunningService` 的 MCP 会话：连接、工具调用与关闭生命周期。

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::Mutex as StdMutex;
use std::time::Duration;

use rmcp::model::CallToolRequestParams;
use rmcp::service::{ClientServiceExt, RoleClient, RunningService, ServiceError};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::Mutex as AsyncMutex;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::harness::execution::CancelToken;
use crate::harness::mcp::{
    McpCatalogChangeSink, McpConnectionInfo, McpError, McpFuture, McpPromptDescriptor,
    McpPromptResult, McpProtocolEra, McpResourceDescriptor, McpResourceReadResult,
    McpResourceTemplateDescriptor, McpSessionOptions, McpToolCallResult, McpToolDescriptor,
};

use super::super::handler::CatalogClientHandler;
use super::super::mapping::{
    build_client_config, connection_info_from_service, descriptor_from_rmcp, lifecycle_mode,
    map_initialize_error, map_service_error, parse_call_result,
};
use super::super::ports::McpSession;
use super::super::subscription::{spawn_catalog_subscription, subscription_filter};

/// 最小请求超时（毫秒）：配置为 0 时按 1ms 处理，避免立即超时。
const MIN_REQUEST_TIMEOUT_MS: u64 = 1;
/// 关闭会话清理时至少等待的超时时间（毫秒）。
const MIN_CLOSE_TIMEOUT_MS: u64 = 1_000;

/// 基于 rmcp `RunningService` 的 MCP 会话实现。
pub struct RmcpSession {
    pub(super) service: AsyncMutex<Option<RunningService<RoleClient, CatalogClientHandler>>>,
    pub(super) info: McpConnectionInfo,
    pub(super) timeout_ms: u64,
    pub(super) max_list_pages: usize,
    pub(super) resource_max_bytes: usize,
    catalog_cancel: watch::Sender<bool>,
    catalog_task: StdMutex<Option<JoinHandle<()>>>,
}

impl RmcpSession {
    /// 通过任意异步读写流建立会话（测试双工流或自定义传输）。
    pub async fn connect_io<R, W>(
        read: R,
        write: W,
        options: McpSessionOptions,
        changes: Arc<dyn McpCatalogChangeSink>,
    ) -> Result<Self, McpError>
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        Self::connect_transport((read, write), options, changes).await
    }

    pub(crate) async fn connect_transport<T, E, A>(
        transport: T,
        options: McpSessionOptions,
        changes: Arc<dyn McpCatalogChangeSink>,
    ) -> Result<Self, McpError>
    where
        T: rmcp::transport::IntoTransport<RoleClient, E, A>,
        E: std::error::Error + Send + Sync + 'static,
    {
        let timeout_ms = options.timeout_ms.max(MIN_REQUEST_TIMEOUT_MS);
        let client_config = build_client_config(&options);
        let handler =
            CatalogClientHandler::new(client_config, Arc::clone(&changes), options.auto_refresh);
        let lifecycle = lifecycle_mode(options.handshake);
        let serve = handler.serve_with_lifecycle(transport, lifecycle);
        let service = tokio::time::timeout(Duration::from_millis(timeout_ms), serve)
            .await
            .map_err(|_| McpError::Timeout(timeout_ms))?
            .map_err(map_initialize_error)?;
        let info = connection_info_from_service(&service, options.handshake);
        let (catalog_cancel, cancel_rx) = watch::channel(false);
        let task = if options.auto_refresh && info.era == McpProtocolEra::Stateless2026 {
            subscription_filter(&info.capabilities).map(|filter| {
                spawn_catalog_subscription(
                    service.peer().clone(),
                    Arc::clone(&changes),
                    filter,
                    timeout_ms,
                    cancel_rx,
                )
            })
        } else {
            None
        };
        Ok(Self {
            service: AsyncMutex::new(Some(service)),
            info,
            timeout_ms,
            max_list_pages: options.max_list_pages.max(1),
            resource_max_bytes: options.resource_max_bytes,
            catalog_cancel,
            catalog_task: StdMutex::new(task),
        })
    }

    pub(super) fn service_error() -> McpError {
        McpError::Transport("MCP 会话已关闭".to_owned())
    }

    fn take_catalog_task(&self) -> Option<JoinHandle<()>> {
        self.catalog_task
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }

    pub(super) async fn await_with_cancel<F, T>(
        &self,
        cancel: &CancelToken,
        future: F,
    ) -> Result<T, McpError>
    where
        F: std::future::Future<Output = Result<T, ServiceError>>,
    {
        if *cancel.borrow() {
            return Err(McpError::Cancelled);
        }
        let mut cancel_watch = cancel.clone();
        let timeout = tokio::time::timeout(Duration::from_millis(self.timeout_ms), future);
        tokio::pin!(timeout);
        loop {
            tokio::select! {
                result = &mut timeout => return Self::map_timeout(result, self.timeout_ms),
                changed = cancel_watch.changed() => {
                    if changed.is_ok() && *cancel_watch.borrow() {
                        return Err(McpError::Cancelled);
                    }
                    if changed.is_err() {
                        break;
                    }
                }
            }
        }
        Self::map_timeout(timeout.await, self.timeout_ms)
    }

    fn map_timeout<T>(
        result: Result<Result<T, ServiceError>, tokio::time::error::Elapsed>,
        timeout_ms: u64,
    ) -> Result<T, McpError> {
        match result {
            Err(_) => Err(McpError::Timeout(timeout_ms)),
            Ok(Ok(value)) => Ok(value),
            Ok(Err(error)) => Err(map_service_error(error)),
        }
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
                    .list_all_tools_with_max_pages(self.max_list_pages),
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

    fn list_resources(
        &self,
        cancel: CancelToken,
    ) -> McpFuture<'_, Result<Vec<McpResourceDescriptor>, McpError>> {
        Box::pin(async move { self.list_resources_impl(&cancel).await })
    }

    fn list_resource_templates(
        &self,
        cancel: CancelToken,
    ) -> McpFuture<'_, Result<Vec<McpResourceTemplateDescriptor>, McpError>> {
        Box::pin(async move { self.list_resource_templates_impl(&cancel).await })
    }

    fn read_resource(
        &self,
        uri: String,
        cancel: CancelToken,
    ) -> McpFuture<'_, Result<McpResourceReadResult, McpError>> {
        Box::pin(async move { self.read_resource_impl(uri, &cancel).await })
    }

    fn list_prompts(
        &self,
        cancel: CancelToken,
    ) -> McpFuture<'_, Result<Vec<McpPromptDescriptor>, McpError>> {
        Box::pin(async move { self.list_prompts_impl(&cancel).await })
    }

    fn get_prompt(
        &self,
        name: String,
        arguments: BTreeMap<String, String>,
        cancel: CancelToken,
    ) -> McpFuture<'_, Result<McpPromptResult, McpError>> {
        Box::pin(async move { self.get_prompt_impl(name, arguments, &cancel).await })
    }

    fn close(&self) -> McpFuture<'_, Result<(), McpError>> {
        Box::pin(async move {
            let _ = self.catalog_cancel.send(true);
            if let Some(mut task) = self.take_catalog_task() {
                let wait_ms = self.timeout_ms.max(MIN_CLOSE_TIMEOUT_MS);
                if tokio::time::timeout(Duration::from_millis(wait_ms), &mut task)
                    .await
                    .is_err()
                {
                    task.abort();
                }
            }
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

impl Drop for RmcpSession {
    fn drop(&mut self) {
        let _ = self.catalog_cancel.send(true);
        if let Some(task) = self.take_catalog_task() {
            task.abort();
        }
    }
}
