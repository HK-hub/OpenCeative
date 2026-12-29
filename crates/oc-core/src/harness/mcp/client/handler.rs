//! Legacy MCP 通知处理：把 rmcp `ClientHandler` 回调转发到统一目录变化 sink。

use std::sync::Arc;

use rmcp::handler::client::ClientHandler;
use rmcp::model::ClientConfig;
use rmcp::service::{NotificationContext, RoleClient};

use crate::harness::mcp::{McpCatalogChangeSink, McpCatalogKind};

/// 携带目录变化 sink 的 rmcp 客户端 handler。
pub(super) struct CatalogClientHandler {
    config: ClientConfig,
    changes: Arc<dyn McpCatalogChangeSink>,
    enabled: bool,
}

impl CatalogClientHandler {
    /// 创建 handler；`enabled=false` 时忽略通知（不失效缓存/不触发刷新）。
    pub(super) fn new(
        config: ClientConfig,
        changes: Arc<dyn McpCatalogChangeSink>,
        enabled: bool,
    ) -> Self {
        Self {
            config,
            changes,
            enabled,
        }
    }

    fn notify(&self, kind: McpCatalogKind) {
        if self.enabled {
            self.changes.catalog_changed(kind);
        }
    }
}

impl ClientHandler for CatalogClientHandler {
    fn get_info(&self) -> ClientConfig {
        self.config.clone()
    }

    async fn on_tool_list_changed(&self, _context: NotificationContext<RoleClient>) {
        self.notify(McpCatalogKind::Tools);
    }

    async fn on_resource_list_changed(&self, _context: NotificationContext<RoleClient>) {
        self.notify(McpCatalogKind::Resources);
    }

    async fn on_prompt_list_changed(&self, _context: NotificationContext<RoleClient>) {
        self.notify(McpCatalogKind::Prompts);
    }
}
