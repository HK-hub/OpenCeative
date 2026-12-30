//! MCP Elicitation 交互代理、RPC 与 stdio 会话重启退避测试。

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::goal_support::call_rpc;
use common::mcp::{UnreachableSessionFactory, stdio_config};
use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::CoreService;
use oc_core::harness::clock::ManualClock;
use oc_core::harness::{
    DefaultMcpClientManager, McpClientManager, McpElicitationAction, McpElicitationBroker,
    McpElicitationRequest, McpHandshakeMode, McpSettings, MockProvider,
};
use oc_protocol::{
    JsonRpcErrorCode, McpElicitationActionDto, McpElicitationListResult,
    McpElicitationRespondParams, methods,
};

fn request() -> McpElicitationRequest {
    McpElicitationRequest {
        message: "需要确认操作".to_owned(),
        schema: None,
        url: None,
    }
}

#[tokio::test]
async fn broker_waits_for_response_and_times_out_to_decline() {
    let clock = Arc::new(ManualClock::new(1_000));
    let broker = Arc::new(McpElicitationBroker::new(clock, 60_000));
    let pending = Arc::clone(&broker);
    let task = tokio::spawn(async move { pending.request(request()).await });
    for _ in 0..100 {
        if !broker.list().is_empty() {
            break;
        }
        tokio::task::yield_now().await;
    }
    let items = broker.list();
    assert_eq!(items.len(), 1);
    assert!(broker.respond(
        &items[0].id,
        oc_core::harness::McpElicitationResponse {
            action: McpElicitationAction::Accept,
            content: Some(serde_json::json!({"ok": true})),
        }
    ));
    let response = task.await.expect("等待任务");
    assert_eq!(response.action, McpElicitationAction::Accept);
    assert_eq!(response.content, Some(serde_json::json!({"ok": true})));

    let short = Arc::new(McpElicitationBroker::new(
        Arc::new(ManualClock::new(1_000)),
        20,
    ));
    let response = tokio::time::timeout(Duration::from_secs(2), short.request(request()))
        .await
        .expect("不应外部超时");
    assert_eq!(response.action, McpElicitationAction::Decline);
}

#[tokio::test]
async fn elicitation_rpc_lists_and_responds_pending_request() {
    let root = temp_root("oc-mcp-elicitation-rpc");
    let (repositories, _session_id) = setup_session(&root).await;
    let service = CoreService::with_provider(
        repositories,
        TEST_AUTH_TOKEN,
        "test",
        Arc::new(MockProvider::new(Vec::new())),
    )
    .expect("CoreService");
    let mut state = initialized_state(&service).await;
    let broker = service.mcp_elicitation_broker();
    let pending = Arc::clone(&broker);
    let task = tokio::spawn(async move { pending.request(request()).await });
    for _ in 0..200 {
        if !broker.list().is_empty() {
            break;
        }
        tokio::task::yield_now().await;
    }
    let list = call_rpc(
        &service,
        &mut state,
        1,
        methods::MCP_ELICITATION_LIST,
        serde_json::json!({}),
    )
    .await;
    let listed: McpElicitationListResult =
        serde_json::from_value(list.result.expect("结果")).expect("解析列表");
    assert_eq!(listed.pending.len(), 1);
    let id = listed.pending[0].id.clone();
    let response = call_rpc(
        &service,
        &mut state,
        2,
        methods::MCP_ELICITATION_RESPOND,
        serde_json::to_value(McpElicitationRespondParams {
            id,
            action: McpElicitationActionDto::Decline,
            content: None,
        })
        .expect("参数"),
    )
    .await;
    assert!(response.result.is_some());
    assert_eq!(
        task.await.expect("等待任务").action,
        McpElicitationAction::Decline
    );
    let missing = call_rpc(
        &service,
        &mut state,
        3,
        methods::MCP_ELICITATION_RESPOND,
        serde_json::to_value(McpElicitationRespondParams {
            id: "missing".to_owned(),
            action: McpElicitationActionDto::Cancel,
            content: None,
        })
        .expect("参数"),
    )
    .await;
    assert_eq!(
        missing.error.expect("应报错").code,
        JsonRpcErrorCode::NOT_FOUND
    );
}

#[tokio::test]
async fn failed_connect_enters_exponential_backoff_and_recovers() {
    let clock = Arc::new(ManualClock::new(10_000));
    let settings = McpSettings {
        restart_base_ms: 100,
        restart_max_ms: 400,
        ..McpSettings::default()
    };
    let manager = DefaultMcpClientManager::new(
        vec![stdio_config("unreachable", McpHandshakeMode::Auto)],
        Arc::new(UnreachableSessionFactory),
    )
    .expect("管理器")
    .with_settings(settings)
    .with_clock(Arc::clone(&clock) as Arc<dyn oc_core::harness::Clock>);
    let first = manager.list_tools("unreachable").await;
    assert!(first.is_err());
    let blocked = manager.list_tools("unreachable").await;
    assert!(matches!(
        blocked,
        Err(oc_core::harness::McpError::Transport(_))
    ));
    assert!(blocked.unwrap_err().to_string().contains("退避中"));
    clock.advance_ms(100);
    let second = manager.list_tools("unreachable").await;
    assert!(second.is_err());
    assert!(!second.unwrap_err().to_string().contains("退避中"));
}
