//! 基于 rmcp `RunningService` 的 MCP 会话：连接、工具调用与关闭生命周期。

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::Mutex as StdMutex;
use std::time::Duration;

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, CancelTaskParams, CreateTaskResult,
    GetTaskParams, TASKS_EXTENSION_ID, TaskPayload,
};
use rmcp::service::{ClientServiceExt, RoleClient, RunningService, ServiceError};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::Mutex as AsyncMutex;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::harness::execution::CancelToken;
use crate::harness::mcp::{
    DenyMcpServerRequestHandler, McpCatalogChangeSink, McpConnectionInfo, McpError, McpFuture,
    McpPromptDescriptor, McpPromptResult, McpProtocolEra, McpResourceDescriptor,
    McpResourceReadResult, McpResourceTemplateDescriptor, McpServerRequestHandler,
    McpSessionOptions, McpToolCallResult, McpToolDescriptor,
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
        Self::connect_transport(
            (read, write),
            options,
            changes,
            Arc::new(DenyMcpServerRequestHandler),
        )
        .await
    }

    pub(crate) async fn connect_transport<T, E, A>(
        transport: T,
        options: McpSessionOptions,
        changes: Arc<dyn McpCatalogChangeSink>,
        server_requests: Arc<dyn McpServerRequestHandler>,
    ) -> Result<Self, McpError>
    where
        T: rmcp::transport::IntoTransport<RoleClient, E, A>,
        E: std::error::Error + Send + Sync + 'static,
    {
        let timeout_ms = options.timeout_ms.max(MIN_REQUEST_TIMEOUT_MS);
        let client_config = build_client_config(&options);
        let handler = CatalogClientHandler::new(
            client_config,
            Arc::clone(&changes),
            options.auto_refresh,
            server_requests,
        );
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
            let tasks_enabled = self
                .info
                .server_capabilities
                .get("extensions")
                .and_then(|extensions| extensions.get(TASKS_EXTENSION_ID))
                .is_some();
            if tasks_enabled {
                return self.call_task_tool(service, params, &cancel).await;
            }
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

impl RmcpSession {
    async fn call_task_tool(
        &self,
        service: &RunningService<RoleClient, CatalogClientHandler>,
        params: CallToolRequestParams,
        cancel: &CancelToken,
    ) -> Result<McpToolCallResult, McpError> {
        let timeout_ms = self.timeout_ms;
        let mut cancel_watch = cancel.clone();
        let response = tokio::select! {
            _ = cancel_watch.changed() => return Err(McpError::Cancelled),
            result = tokio::time::timeout(
                Duration::from_millis(timeout_ms),
                service.call_tool_once(params),
            ) => match result {
                Err(_) => return Err(McpError::Timeout(timeout_ms)),
                Ok(Ok(response)) => response,
                Ok(Err(error)) => return Err(map_service_error(error)),
            }
        };
        match response {
            CallToolResponse::Complete(result) => parse_call_result(result),
            CallToolResponse::Task(task) => self.poll_task(service, task, cancel).await,
            CallToolResponse::InputRequired(_) => Err(McpError::Unsupported(
                "MCP Tasks 与 MRTR input_required 组合暂不支持".to_owned(),
            )),
            _ => Err(McpError::Unsupported(
                "MCP 返回了未知的工具调用响应类型".to_owned(),
            )),
        }
    }

    async fn poll_task(
        &self,
        service: &RunningService<RoleClient, CatalogClientHandler>,
        task: CreateTaskResult,
        cancel: &CancelToken,
    ) -> Result<McpToolCallResult, McpError> {
        const MIN_POLL_MS: u64 = 50;
        const MAX_POLL_MS: u64 = 5_000;
        const DEFAULT_POLL_MS: u64 = 500;
        const MAX_TASK_WAIT_MS: u64 = 300_000;
        let task_id = task.task.task_id;
        let mut interval_ms = task
            .task
            .poll_interval_ms
            .unwrap_or(DEFAULT_POLL_MS)
            .clamp(MIN_POLL_MS, MAX_POLL_MS);
        let deadline = tokio::time::Instant::now()
            + Duration::from_millis((self.timeout_ms * 5).clamp(1_000, MAX_TASK_WAIT_MS));
        loop {
            if *cancel.borrow() {
                let _ = service
                    .peer()
                    .cancel_task(CancelTaskParams::new(task_id))
                    .await;
                return Err(McpError::Cancelled);
            }
            let result = match tokio::time::timeout(
                Duration::from_millis(self.timeout_ms),
                service.get_task(GetTaskParams::new(task_id.clone())),
            )
            .await
            {
                Err(_) => return Err(McpError::Timeout(self.timeout_ms)),
                Ok(Err(error)) => return Err(map_service_error(error)),
                Ok(Ok(result)) => result,
            };
            if let Some(poll) = result.task.task.poll_interval_ms {
                interval_ms = poll.clamp(MIN_POLL_MS, MAX_POLL_MS);
            }
            match result.task.payload {
                TaskPayload::Completed { result } => {
                    let result: CallToolResult = serde_json::from_value(Value::Object(result))
                        .map_err(|error| {
                            McpError::Protocol(format!("解析 MCP 任务结果失败：{error}"))
                        })?;
                    return parse_call_result(result);
                }
                TaskPayload::Failed { error } => {
                    return Err(McpError::Protocol(format!(
                        "MCP 任务失败：{}",
                        serde_json::to_string(&error).unwrap_or_default()
                    )));
                }
                TaskPayload::Cancelled => return Err(McpError::Cancelled),
                TaskPayload::InputRequired { .. } => {
                    return Err(McpError::Unsupported(
                        "MCP 任务进入 input_required，但未配置任务输入处理器".to_owned(),
                    ));
                }
                TaskPayload::Working => {}
                _ => {}
            }
            if tokio::time::Instant::now() >= deadline {
                let _ = service
                    .peer()
                    .cancel_task(CancelTaskParams::new(task_id))
                    .await;
                return Err(McpError::Timeout(self.timeout_ms));
            }
            let mut cancel_wait = cancel.clone();
            tokio::select! {
                _ = cancel_wait.changed() => {
                    let _ = service.peer().cancel_task(CancelTaskParams::new(task_id)).await;
                    return Err(McpError::Cancelled);
                }
                _ = tokio::time::sleep(Duration::from_millis(interval_ms)) => {}
            }
        }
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
