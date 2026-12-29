//! MCP 工具目录同步服务：初始严格注册、通知触发的增量 reconcile 与后台循环。

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex as StdMutex};

use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::harness::mcp::{McpError, McpToolAdapter, mcp_tool_name};
use crate::harness::tools::ToolRegistry;

use super::ports::McpClientManager;
use super::registration::register_mcp_tools;

/// MCP 工具目录同步服务。
pub struct McpToolSyncService {
    manager: Arc<dyn McpClientManager>,
    registry: Arc<dyn ToolRegistry>,
    servers: Vec<String>,
    initial_revisions: BTreeMap<String, u64>,
    registered: StdMutex<BTreeMap<String, Vec<String>>>,
}

impl McpToolSyncService {
    /// 创建同步服务并记录各服务器初始工具 revision。
    pub fn new(
        manager: Arc<dyn McpClientManager>,
        registry: Arc<dyn ToolRegistry>,
        servers: Vec<String>,
    ) -> Self {
        let initial_revisions = servers
            .iter()
            .map(|server| (server.clone(), manager.tool_list_revision(server)))
            .collect();
        Self {
            manager,
            registry,
            servers,
            initial_revisions,
            registered: StdMutex::new(BTreeMap::new()),
        }
    }

    /// 初始注册全部服务器工具（严格冲突检查）并记录归属名。
    pub async fn register_initial(&self) -> Result<Vec<String>, McpError> {
        let mut all = Vec::new();
        for server in &self.servers {
            let names = register_mcp_tools(
                self.registry.as_ref(),
                Arc::clone(&self.manager),
                std::slice::from_ref(server),
            )
            .await?;
            self.registered
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(server.clone(), names.clone());
            all.extend(names);
        }
        Ok(all)
    }

    /// 重新拉取指定服务器工具并原子应用差异（失败保留旧工具）。
    pub async fn sync_server(&self, server: &str) -> Result<Vec<String>, McpError> {
        let descriptors = self.manager.refresh_tools(server).await?;
        let previous = self
            .registered
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(server)
            .cloned()
            .unwrap_or_default();
        let previous_set: BTreeSet<&String> = previous.iter().collect();
        let mut seen = BTreeSet::new();
        let mut desired = Vec::with_capacity(descriptors.len());
        for descriptor in descriptors {
            let full_name = mcp_tool_name(server, &descriptor.name);
            if !seen.insert(full_name.clone()) {
                return Err(McpError::ToolConflict(full_name));
            }
            if self.registry.get(&full_name).is_some() && !previous_set.contains(&full_name) {
                return Err(McpError::ToolConflict(full_name));
            }
            desired.push((full_name, descriptor));
        }
        for (full_name, descriptor) in &desired {
            let adapter = McpToolAdapter::new(
                server.to_owned(),
                descriptor.clone(),
                full_name.clone(),
                Arc::clone(&self.manager),
            );
            self.registry.register(Arc::new(adapter));
        }
        for old_name in previous.iter().filter(|name| !seen.contains(*name)) {
            self.registry.unregister(old_name);
        }
        let names: Vec<String> = desired.into_iter().map(|(name, _)| name).collect();
        self.registered
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(server.to_owned(), names.clone());
        Ok(names)
    }

    /// 启动后台同步循环；通知由 watch 合并，失败保留旧工具。
    pub fn spawn(self: Arc<Self>) -> McpToolSyncHandle {
        let (cancel_tx, mut cancel_rx) = watch::channel(false);
        let service = Arc::clone(&self);
        let task = tokio::spawn(async move {
            let servers = service.servers.clone();
            let mut synced = service.initial_revisions.clone();
            loop {
                let revision = service.manager.catalog_change_revision();
                for server in &servers {
                    let current = service.manager.tool_list_revision(server);
                    if synced.get(server).copied().unwrap_or(0) == current {
                        continue;
                    }
                    synced.insert(server.clone(), current);
                    if let Err(error) = service.sync_server(server).await {
                        tracing::warn!(server = %server, error = %error, "刷新 MCP 工具目录失败，保留旧工具");
                    }
                }
                tokio::select! {
                    changed = cancel_rx.changed() => {
                        if changed.is_err() || *cancel_rx.borrow() {
                            break;
                        }
                    }
                    result = service.manager.wait_catalog_change(revision) => {
                        if let Err(error) = result {
                            if *cancel_rx.borrow() {
                                break;
                            }
                            tracing::debug!(error = %error, "等待 MCP 目录变化失败，结束同步循环");
                            break;
                        }
                    }
                }
            }
        });
        McpToolSyncHandle {
            cancel: cancel_tx,
            task: StdMutex::new(Some(task)),
        }
    }
}

/// 后台同步任务句柄：显式 `shutdown` 或 `Drop` 兜底终止。
pub struct McpToolSyncHandle {
    cancel: watch::Sender<bool>,
    task: StdMutex<Option<JoinHandle<()>>>,
}

impl McpToolSyncHandle {
    /// 发送取消信号并等待后台同步任务退出。
    pub async fn shutdown(&self) {
        let _ = self.cancel.send(true);
        let task = self
            .task
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(task) = task {
            let _ = task.await;
        }
    }
}

impl Drop for McpToolSyncHandle {
    fn drop(&mut self) {
        let _ = self.cancel.send(true);
        let task = self
            .task
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(task) = task {
            task.abort();
        }
    }
}
