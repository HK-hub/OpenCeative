//! 默认 MCP 客户端管理器：会话缓存、工具缓存与惰性重连。

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use serde_json::Value;
use tokio::sync::Mutex as AsyncMutex;

use crate::harness::execution::CancelToken;
use crate::harness::mcp::{McpError, McpFuture, McpServerConfig};

use super::ports::{McpClientManager, McpSession, McpSessionFactory};
use super::types::{McpConnectionInfo, McpToolCallResult, McpToolDescriptor};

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
