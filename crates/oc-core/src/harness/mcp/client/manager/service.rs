//! 默认 MCP 客户端管理器：会话缓存、目录缓存与惰性重连。

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use tokio::sync::Mutex as AsyncMutex;

use crate::harness::mcp::{
    McpConnectionInfo, McpError, McpPromptDescriptor, McpResourceDescriptor,
    McpResourceTemplateDescriptor, McpServerConfig, McpSettings, McpToolDescriptor,
};

use super::super::ports::{McpSession, McpSessionFactory};
use super::state::{Cached, CatalogWatch, ManagerChangeSink, ServerCatalogState};

/// 默认 MCP 客户端管理器：会话缓存、三类目录缓存与目录变更 watch。
pub struct DefaultMcpClientManager {
    pub(super) servers: BTreeMap<String, McpServerConfig>,
    pub(super) factory: Arc<dyn McpSessionFactory>,
    pub(super) settings: McpSettings,
    pub(super) sessions: AsyncMutex<HashMap<String, Arc<dyn McpSession>>>,
    pub(super) states: BTreeMap<String, Arc<ServerCatalogState>>,
    pub(super) watch: Arc<CatalogWatch>,
    pub(super) tools: AsyncMutex<HashMap<String, Cached<Vec<McpToolDescriptor>>>>,
    pub(super) resources: AsyncMutex<HashMap<String, Cached<Vec<McpResourceDescriptor>>>>,
    pub(super) resource_templates:
        AsyncMutex<HashMap<String, Cached<Vec<McpResourceTemplateDescriptor>>>>,
    pub(super) prompts: AsyncMutex<HashMap<String, Cached<Vec<McpPromptDescriptor>>>>,
}

impl DefaultMcpClientManager {
    /// 使用服务器配置与会话工厂创建管理器（默认 MCP 设置）。
    pub fn new(
        servers: Vec<McpServerConfig>,
        factory: Arc<dyn McpSessionFactory>,
    ) -> Result<Self, McpError> {
        Self::build(servers, factory, McpSettings::default())
    }

    /// 设置 MCP 目录刷新、分页与资源读取配置。
    pub fn with_settings(mut self, settings: McpSettings) -> Self {
        self.settings = settings;
        self
    }

    fn build(
        servers: Vec<McpServerConfig>,
        factory: Arc<dyn McpSessionFactory>,
        settings: McpSettings,
    ) -> Result<Self, McpError> {
        let mut server_map = BTreeMap::new();
        let mut states = BTreeMap::new();
        for config in servers {
            if !config.enabled {
                continue;
            }
            config.validate()?;
            let name = config.name.clone();
            if server_map.insert(name.clone(), config).is_some() {
                return Err(McpError::InvalidConfig("MCP 服务器名称重复".to_owned()));
            }
            states.insert(name, Arc::new(ServerCatalogState::new()));
        }
        Ok(Self {
            servers: server_map,
            factory,
            settings,
            sessions: AsyncMutex::new(HashMap::new()),
            states,
            watch: Arc::new(CatalogWatch::new()),
            tools: AsyncMutex::new(HashMap::new()),
            resources: AsyncMutex::new(HashMap::new()),
            resource_templates: AsyncMutex::new(HashMap::new()),
            prompts: AsyncMutex::new(HashMap::new()),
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

    /// 主动关闭指定服务器的会话并清理缓存。
    pub async fn close_server(&self, server: &str) {
        self.drop_session(server).await;
    }

    pub(super) fn state(&self, server: &str) -> Result<Arc<ServerCatalogState>, McpError> {
        self.states
            .get(server)
            .cloned()
            .ok_or_else(|| McpError::NotConnected(server.to_owned()))
    }

    async fn clear_caches(&self, server: &str) {
        self.tools.lock().await.remove(server);
        self.resources.lock().await.remove(server);
        self.resource_templates.lock().await.remove(server);
        self.prompts.lock().await.remove(server);
    }

    pub(super) async fn ensure_connected_impl(&self, server: &str) -> Result<(), McpError> {
        let config = self
            .servers
            .get(server)
            .ok_or_else(|| McpError::NotConnected(server.to_owned()))?;
        let mut sessions = self.sessions.lock().await;
        if sessions.contains_key(server) {
            return Ok(());
        }
        let state = self.state(server)?;
        let sink = Arc::new(ManagerChangeSink::new(
            Arc::clone(&state),
            Arc::clone(&self.watch),
            self.settings.auto_refresh,
        ));
        let session = self.factory.connect(config, sink).await?;
        sessions.insert(server.to_owned(), session);
        drop(sessions);
        state.invalidate_all();
        self.watch.bump();
        self.clear_caches(server).await;
        Ok(())
    }

    pub(super) async fn session(&self, server: &str) -> Result<Arc<dyn McpSession>, McpError> {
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

    pub(super) async fn drop_session(&self, server: &str) {
        let session = self.sessions.lock().await.remove(server);
        if let Some(session) = session {
            let _ = session.close().await;
        }
        self.clear_caches(server).await;
        if let Some(state) = self.states.get(server) {
            state.invalidate_all();
        }
        self.watch.bump();
    }

    pub(super) async fn with_session_retry<T, F, Fut>(
        &self,
        server: &str,
        call: F,
    ) -> Result<T, McpError>
    where
        F: Fn(Arc<dyn McpSession>) -> Fut,
        Fut: Future<Output = Result<T, McpError>>,
    {
        let session = self.session(server).await?;
        match call(session).await {
            Err(McpError::Transport(_)) => {
                // 连接层失效（服务器崩溃/重启）时丢弃旧会话并重连一次。
                self.drop_session(server).await;
                let session = self.session(server).await?;
                call(session).await
            }
            other => other,
        }
    }

    async fn fetch_tools(&self, server: &str) -> Result<Vec<McpToolDescriptor>, McpError> {
        let session = self.session(server).await?;
        match session.list_tools().await {
            Err(McpError::Transport(_)) => {
                self.drop_session(server).await;
                let session = self.session(server).await?;
                session.list_tools().await
            }
            other => other,
        }
    }

    pub(super) async fn list_tools_impl(
        &self,
        server: &str,
    ) -> Result<Vec<McpToolDescriptor>, McpError> {
        self.ensure_connected_impl(server).await?;
        let state = self.state(server)?;
        let generation = state.tools_generation.load(Ordering::Acquire);
        if let Some(cached) = self.tools.lock().await.get(server)
            && cached.generation == generation
        {
            return Ok(cached.items.clone());
        }
        let items = self.fetch_tools(server).await?;
        if state.tools_generation.load(Ordering::Acquire) == generation {
            self.tools.lock().await.insert(
                server.to_owned(),
                Cached {
                    generation,
                    items: items.clone(),
                },
            );
        }
        Ok(items)
    }

    pub(super) async fn refresh_tools_impl(
        &self,
        server: &str,
    ) -> Result<Vec<McpToolDescriptor>, McpError> {
        self.tools.lock().await.remove(server);
        self.ensure_connected_impl(server).await?;
        let state = self.state(server)?;
        let generation = state.tools_generation.load(Ordering::Acquire);
        let items = self.fetch_tools(server).await?;
        if state.tools_generation.load(Ordering::Acquire) == generation {
            self.tools.lock().await.insert(
                server.to_owned(),
                Cached {
                    generation,
                    items: items.clone(),
                },
            );
        }
        Ok(items)
    }

    pub(super) async fn wait_change_impl(&self, since: u64) -> Result<u64, McpError> {
        let mut receiver = self.watch.tx.subscribe();
        loop {
            let current = *receiver.borrow_and_update();
            if current != since {
                return Ok(current);
            }
            receiver
                .changed()
                .await
                .map_err(|_| McpError::Transport("MCP 管理器已关闭".to_owned()))?;
        }
    }
}
