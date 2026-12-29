//! MCP 管理器 generation 缓存/watch 与工具注册表自动同步测试。

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::mcp::{
    ControllableFactory, ControllableSession, full_capabilities, stdio_config, tool_descriptor,
};
use oc_core::harness::{
    CancelToken, DefaultMcpClientManager, InMemoryToolRegistry, McpCatalogKind, McpClientManager,
    McpError, McpHandshakeMode, McpToolSyncService, Tool, ToolContext, ToolError, ToolFuture,
    ToolOutput, ToolRegistry,
};
use oc_protocol::ApprovalRisk;
use serde_json::{Value, json};

const WAIT_ATTEMPTS: usize = 400;
const WAIT_INTERVAL: Duration = Duration::from_millis(10);

fn cancel() -> CancelToken {
    tokio::sync::watch::channel(false).1
}

struct DummyTool {
    name: String,
}

impl DummyTool {
    fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
        }
    }
}

impl Tool for DummyTool {
    fn name(&self) -> &str {
        &self.name
    }

    fn description(&self) -> &str {
        "dummy"
    }

    fn parameters_schema(&self) -> Value {
        json!({"type": "object"})
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Low
    }

    fn execute<'a>(
        &'a self,
        _context: &'a ToolContext,
        _arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move { Ok(ToolOutput::success("ok")) })
    }
}

async fn wait_until<F: Fn() -> bool>(check: F, message: &str) {
    for _ in 0..WAIT_ATTEMPTS {
        if check() {
            return;
        }
        tokio::time::sleep(WAIT_INTERVAL).await;
    }
    panic!("等待条件超时：{message}");
}

fn manager_with(
    session: Arc<ControllableSession>,
) -> (Arc<DefaultMcpClientManager>, Arc<ControllableFactory>) {
    let factory = Arc::new(ControllableFactory::new(session));
    let manager = DefaultMcpClientManager::new(
        vec![stdio_config("mock", McpHandshakeMode::Legacy)],
        factory.clone(),
    )
    .expect("创建管理器");
    (Arc::new(manager), factory)
}

#[tokio::test]
async fn manager_caches_catalog_and_invalidates_on_notification() {
    let session = Arc::new(ControllableSession::new(full_capabilities()));
    session.set_tools(vec![tool_descriptor("alpha", "v1")]);
    session.set_resources(vec![oc_core::harness::McpResourceDescriptor {
        uri: "doc://a".to_owned(),
        name: "A".to_owned(),
        title: None,
        description: None,
        mime_type: None,
        size: None,
    }]);
    let (manager, factory) = manager_with(session.clone());
    assert_eq!(manager.server_names(), vec!["mock".to_owned()]);

    let first = manager.list_tools("mock").await.expect("首次工具列表");
    let second = manager.list_tools("mock").await.expect("缓存工具列表");
    assert_eq!(first.len(), 1);
    assert_eq!(second[0].description, "v1");
    assert_eq!(session.tool_list_calls(), 1);
    assert_eq!(factory.connect_count(), 1);

    let before_revision = manager.tool_list_revision("mock");
    let since = manager.catalog_change_revision();
    session.set_tools(vec![
        tool_descriptor("alpha", "v2"),
        tool_descriptor("beta", "new"),
    ]);
    factory.sink().catalog_changed(McpCatalogKind::Tools);
    assert!(manager.tool_list_revision("mock") > before_revision);
    assert!(manager.wait_catalog_change(since).await.expect("等待变化") > since);
    let refreshed = manager.list_tools("mock").await.expect("刷新工具列表");
    assert_eq!(refreshed.len(), 2);
    assert_eq!(session.tool_list_calls(), 2);

    let _ = manager
        .list_resources("mock", cancel())
        .await
        .expect("资源列表");
    let _ = manager
        .list_resources("mock", cancel())
        .await
        .expect("缓存资源列表");
    assert_eq!(session.resource_list_calls(), 1);
    factory.sink().catalog_changed(McpCatalogKind::Resources);
    let _ = manager
        .list_resources("mock", cancel())
        .await
        .expect("刷新资源列表");
    assert_eq!(session.resource_list_calls(), 2);
}

#[tokio::test]
async fn tool_sync_service_reconciles_adds_removes_and_updates() {
    let session = Arc::new(ControllableSession::new(full_capabilities()));
    session.set_tools(vec![tool_descriptor("alpha", "v1")]);
    let (manager, factory) = manager_with(session.clone());
    let manager: Arc<dyn McpClientManager> = manager;
    let registry = Arc::new(InMemoryToolRegistry::new());
    let service = Arc::new(McpToolSyncService::new(
        Arc::clone(&manager),
        registry.clone(),
        vec!["mock".to_owned()],
    ));
    let names = service.register_initial().await.expect("初始注册");
    assert_eq!(names, vec!["mcp__mock__alpha".to_owned()]);
    assert!(registry.get("mcp__mock__alpha").is_some());

    let handle = service.spawn();
    session.set_tools(vec![
        tool_descriptor("alpha", "v2"),
        tool_descriptor("beta", "b"),
    ]);
    factory.sink().catalog_changed(McpCatalogKind::Tools);
    wait_until(
        || {
            registry.get("mcp__mock__beta").is_some()
                && registry
                    .get("mcp__mock__alpha")
                    .is_some_and(|tool| tool.description() == "v2")
        },
        "新增与更新工具",
    )
    .await;

    session.set_tools(vec![tool_descriptor("beta", "b")]);
    factory.sink().catalog_changed(McpCatalogKind::Tools);
    wait_until(|| registry.get("mcp__mock__alpha").is_none(), "移除工具").await;
    handle.shutdown().await;
}

#[tokio::test]
async fn tool_sync_conflict_and_refresh_failure_keep_existing_tools() {
    let session = Arc::new(ControllableSession::new(full_capabilities()));
    session.set_tools(vec![tool_descriptor("alpha", "v1")]);
    let (manager, _factory) = manager_with(session.clone());
    let manager: Arc<dyn McpClientManager> = manager;
    let registry = Arc::new(InMemoryToolRegistry::new());
    let service = Arc::new(McpToolSyncService::new(
        Arc::clone(&manager),
        registry.clone(),
        vec!["mock".to_owned()],
    ));
    service.register_initial().await.expect("初始注册");

    registry.register(Arc::new(DummyTool::new("mcp__mock__gamma")));
    session.set_tools(vec![
        tool_descriptor("alpha", "v1"),
        tool_descriptor("gamma", "server"),
    ]);
    let error = service
        .sync_server("mock")
        .await
        .expect_err("应检测名称冲突");
    assert!(matches!(error, McpError::ToolConflict(_)));
    assert!(registry.get("mcp__mock__alpha").is_some());
    assert_eq!(
        registry
            .get("mcp__mock__gamma")
            .expect("冲突工具保持原样")
            .description(),
        "dummy"
    );

    session.set_fail_tools(true);
    session.set_tools(vec![tool_descriptor("beta", "b")]);
    let error = service.sync_server("mock").await.expect_err("刷新应失败");
    assert!(matches!(error, McpError::Transport(_)));
    assert!(
        registry.get("mcp__mock__alpha").is_some(),
        "刷新失败时应保留旧工具"
    );
}
