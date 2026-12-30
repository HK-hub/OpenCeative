//! CoreService 的 MCP 工具装配与目录同步能力。

use std::sync::Arc;

use crate::harness::mcp::{
    DefaultMcpClientManager, McpClientManager, McpError, McpServerConfig, McpToolSyncService,
    ProviderMcpServerRequestHandler, RmcpSessionFactory,
};
use crate::harness::tools::{ToolRegistry, register_mcp_resource_tools};

use super::service::CoreService;

impl CoreService {
    /// 将给定 MCP 管理器发现的工具注册到统一工具注册表，并注册资源/提示词工具。
    ///
    /// `mcp.auto_refresh=true` 时启动目录变化同步任务，返回注册的 MCP 工具全名。
    pub async fn attach_mcp_tools(
        &self,
        manager: Arc<dyn McpClientManager>,
        servers: &[String],
    ) -> Result<Vec<String>, McpError> {
        let tools: Arc<dyn ToolRegistry> = Arc::clone(&self.harness.tools);
        let sync = Arc::new(McpToolSyncService::new(
            Arc::clone(&manager),
            tools,
            servers.to_vec(),
        ));
        let names = sync.register_initial().await?;
        register_mcp_resource_tools(self.harness.tools.as_ref(), manager);
        let handle = self
            .harness
            .current_settings()
            .mcp
            .auto_refresh
            .then(|| sync.spawn());
        let previous = {
            let mut slot = self.mcp_sync.lock().await;
            let previous = slot.take();
            *slot = handle;
            previous
        };
        if let Some(previous) = previous {
            previous.shutdown().await;
        }
        Ok(names)
    }

    /// 停止 MCP 目录同步任务（CLI 关闭前或测试收尾调用）。
    pub async fn shutdown_mcp(&self) {
        let handle = self.mcp_sync.lock().await.take();
        if let Some(handle) = handle {
            handle.shutdown().await;
        }
    }

    /// 按数据库配置启动 MCP stdio 服务器并注册其工具。
    pub async fn attach_configured_mcp_tools(
        &self,
        servers: &[McpServerConfig],
    ) -> Result<Vec<String>, McpError> {
        let enabled: Vec<McpServerConfig> = servers
            .iter()
            .filter(|server| server.enabled)
            .cloned()
            .collect();
        if enabled.is_empty() {
            return Ok(Vec::new());
        }
        let names: Vec<String> = enabled.iter().map(|server| server.name.clone()).collect();
        let settings = self.harness.current_settings().mcp.clone();
        let sampling_model = self.harness.current_settings().default_model.clone();
        let server_requests = Arc::new(
            ProviderMcpServerRequestHandler::new(
                Arc::clone(&self.harness.provider),
                sampling_model,
            )
            .with_elicitation(Arc::clone(&self.mcp_elicitation)),
        );
        let manager: Arc<dyn McpClientManager> = Arc::new(
            DefaultMcpClientManager::new(
                enabled,
                Arc::new(
                    RmcpSessionFactory::builtin(
                        "opencreative-core",
                        self.config.server_version().to_owned(),
                    )
                    .with_settings(settings.clone())
                    .with_server_requests(server_requests),
                ),
            )?
            .with_settings(settings),
        );
        self.attach_mcp_tools(manager, &names).await
    }
}
