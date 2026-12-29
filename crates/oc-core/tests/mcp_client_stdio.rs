//! MCP stdio 集成测试：legacy、Auto 回退、现代 MRTR 与统一审批管线联动。

mod common;

use std::sync::Arc;

use common::mcp::{
    StaticSessionFactory, cancel_channel, session_options, spawn_stdio_mock, stdio_config,
};
use common::mcp_handlers::{
    ASK_TOOL, CLIENT_CAPABILITIES_META_KEY, CLIENT_INFO_META_KEY, E2E_TIMEOUT, ECHO_TOOL,
    ECHO_TOOL_FULL, FAIL_TOOL, FAIL_TOOL_FULL, LEGACY_MOCK_VERSION, MOCK_SERVER_NAME,
    MODERN_SERVER_NAME, PROTOCOL_VERSION_META_KEY, REQUEST_STATE, auto_legacy_handler,
    final_response, legacy_stdio_handler, modern_stdio_handler, request_meta, tool_response,
    wait_for_approval_request,
};
use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::CoreService;
use oc_core::harness::mcp::{LEGACY_PROTOCOL_VERSION, STATELESS_PROTOCOL_VERSION};
use oc_core::harness::{
    ChatProvider, DefaultMcpClientManager, InMemoryToolRegistry, McpClientManager, McpError,
    McpHandshakeMode, McpProtocolEra, McpSession, MockProvider, RmcpSession, ToolRegistry,
    register_mcp_tools,
};
use oc_protocol::{
    ApprovalDecision, ApprovalRespondParams, ApprovalRespondResult, ApprovalRisk, EventKind,
    MessageRole, RequestId, RpcRequest, TurnResultStatus, TurnStartParams, TurnStartResult,
    methods,
};
use serde_json::{Value, json};
use tokio::sync::watch;

#[tokio::test]
async fn legacy_stdio_manager_discovers_calls_and_registers_tools() {
    let ((reader, writer), log, mock_task) = spawn_stdio_mock(legacy_stdio_handler);
    let session = RmcpSession::connect_io(
        reader,
        writer,
        session_options(McpHandshakeMode::Legacy, "opencreative-legacy-test"),
        common::mcp::noop_sink(),
    )
    .await
    .expect("legacy stdio 会话应建立");

    let info = session.info();
    assert_eq!(info.era, McpProtocolEra::Legacy);
    assert_eq!(info.protocol_version, LEGACY_MOCK_VERSION);
    assert_eq!(
        info.instructions.as_deref(),
        Some("legacy mock instructions")
    );
    assert_eq!(info.server_info["name"], "mock-legacy");

    let initialize = log.requests_for("initialize");
    assert_eq!(initialize.len(), 1);
    assert_eq!(
        initialize[0].pointer("/params/protocolVersion"),
        Some(&json!(LEGACY_PROTOCOL_VERSION))
    );
    assert_eq!(
        initialize[0].pointer("/params/clientInfo/name"),
        Some(&json!("opencreative-legacy-test"))
    );
    log.wait_for_notification("notifications/initialized").await;
    assert_eq!(
        log.notifications(),
        vec!["notifications/initialized".to_owned()]
    );

    let session: Arc<dyn McpSession> = Arc::new(session);
    let factory = Arc::new(StaticSessionFactory::new(Arc::clone(&session)));
    let manager = Arc::new(
        DefaultMcpClientManager::new(
            vec![stdio_config(MOCK_SERVER_NAME, McpHandshakeMode::Legacy)],
            factory.clone(),
        )
        .expect("MCP 管理器配置合法"),
    );
    assert!(manager.connection_info(MOCK_SERVER_NAME).await.is_none());

    let tools = manager
        .list_tools(MOCK_SERVER_NAME)
        .await
        .expect("工具发现应成功");
    let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_str()).collect();
    assert_eq!(names, vec![ECHO_TOOL, FAIL_TOOL]);
    assert_eq!(tools[0].description, "回显文本");
    assert_eq!(tools[0].input_schema["required"], json!(["text"]));
    let connected = manager
        .connection_info(MOCK_SERVER_NAME)
        .await
        .expect("管理器应保留连接信息");
    assert_eq!(connected.era, McpProtocolEra::Legacy);
    assert_eq!(factory.connect_count(), 1);

    let list_requests = log.requests_for("tools/list");
    assert_eq!(list_requests.len(), 2, "分页发现应发送两次 tools/list");
    assert_eq!(
        list_requests[1].pointer("/params/cursor"),
        Some(&json!("page-2"))
    );
    manager
        .list_tools(MOCK_SERVER_NAME)
        .await
        .expect("第二次读取应命中缓存");
    assert_eq!(log.requests_for("tools/list").len(), 2);
    manager
        .refresh_tools(MOCK_SERVER_NAME)
        .await
        .expect("刷新应重新发现");
    assert_eq!(log.requests_for("tools/list").len(), 4);

    let (_cancel_tx, cancel_rx) = cancel_channel();
    let echoed = manager
        .call_tool(
            MOCK_SERVER_NAME,
            ECHO_TOOL,
            json!({"text": "hi"}),
            cancel_rx.clone(),
        )
        .await
        .expect("echo 调用应成功");
    assert_eq!(echoed.content, "echo:hi");
    assert!(!echoed.is_error);

    let failed = manager
        .call_tool(MOCK_SERVER_NAME, FAIL_TOOL, json!({}), cancel_rx.clone())
        .await
        .expect("isError 结果仍是协议层成功");
    assert_eq!(failed.content, "boom");
    assert!(failed.is_error);

    let rpc_error = manager
        .call_tool(MOCK_SERVER_NAME, "missing", json!({}), cancel_rx.clone())
        .await
        .expect_err("未知工具应映射为 JSON-RPC 错误");
    assert!(
        matches!(rpc_error, McpError::Rpc { code, .. } if code == common::mcp::RPC_INVALID_PARAMS),
        "实际错误：{rpc_error:?}"
    );

    let protocol_error = manager
        .call_tool(
            MOCK_SERVER_NAME,
            ECHO_TOOL,
            json!("not-an-object"),
            cancel_rx,
        )
        .await
        .expect_err("非对象参数应在本地拒绝");
    assert!(matches!(protocol_error, McpError::Protocol(_)));

    let (_paused_tx, paused_rx) = watch::channel(true);
    let cancelled = manager
        .call_tool(MOCK_SERVER_NAME, ECHO_TOOL, json!({"text": "x"}), paused_rx)
        .await
        .expect_err("已取消令牌应立即返回");
    assert_eq!(cancelled, McpError::Cancelled);

    let registry = InMemoryToolRegistry::new();
    let manager_trait: Arc<dyn McpClientManager> = manager.clone();
    let registered = register_mcp_tools(
        &registry,
        Arc::clone(&manager_trait),
        &[MOCK_SERVER_NAME.to_owned()],
    )
    .await
    .expect("注册 MCP 工具应成功");
    assert_eq!(
        registered,
        vec![ECHO_TOOL_FULL.to_owned(), FAIL_TOOL_FULL.to_owned()]
    );
    let tool = registry.get(ECHO_TOOL_FULL).expect("echo 应已注册");
    assert_eq!(tool.name(), ECHO_TOOL_FULL);
    assert_eq!(tool.description(), "回显文本");
    assert_eq!(tool.risk(), ApprovalRisk::Medium);
    assert!(tool.capabilities().mutating);
    assert!(tool.capabilities().network);

    let conflict = register_mcp_tools(
        &registry,
        Arc::clone(&manager_trait),
        &[MOCK_SERVER_NAME.to_owned()],
    )
    .await
    .expect_err("重复注册应报告冲突");
    assert_eq!(conflict, McpError::ToolConflict(ECHO_TOOL_FULL.to_owned()));

    let missing = manager
        .list_tools("unknown-server")
        .await
        .expect_err("未知服务器应返回 NotConnected");
    assert_eq!(missing, McpError::NotConnected("unknown-server".to_owned()));

    manager.close_server(MOCK_SERVER_NAME).await;
    assert!(manager.connection_info(MOCK_SERVER_NAME).await.is_none());
    mock_task.abort();
}

#[tokio::test]
async fn auto_mode_falls_back_to_legacy_when_discover_is_rejected() {
    let ((reader, writer), log, mock_task) = spawn_stdio_mock(auto_legacy_handler);
    let session = RmcpSession::connect_io(
        reader,
        writer,
        session_options(McpHandshakeMode::Auto, "opencreative-auto-test"),
        common::mcp::noop_sink(),
    )
    .await
    .expect("Auto 模式应回退到 legacy 握手");

    let info = session.info();
    assert_eq!(info.era, McpProtocolEra::Legacy);
    assert_eq!(info.protocol_version, LEGACY_PROTOCOL_VERSION);
    assert_eq!(
        log.methods(),
        vec!["server/discover".to_owned(), "initialize".to_owned()]
    );
    let discover = &log.requests_for("server/discover")[0];
    assert_eq!(
        request_meta(discover, PROTOCOL_VERSION_META_KEY),
        Some(&json!(STATELESS_PROTOCOL_VERSION))
    );
    let initialize = &log.requests_for("initialize")[0];
    assert_eq!(
        initialize.pointer("/params/protocolVersion"),
        Some(&json!(LEGACY_PROTOCOL_VERSION))
    );
    log.wait_for_notification("notifications/initialized").await;
    assert_eq!(
        log.notifications(),
        vec!["notifications/initialized".to_owned()]
    );
    mock_task.abort();
}

#[tokio::test]
async fn auto_mode_negotiates_stateless_protocol_and_drives_mrtr() {
    let ((reader, writer), log, mock_task) = spawn_stdio_mock(modern_stdio_handler);
    let session = RmcpSession::connect_io(
        reader,
        writer,
        session_options(McpHandshakeMode::Auto, "opencreative-modern-test"),
        common::mcp::noop_sink(),
    )
    .await
    .expect("现代协议握手应成功");

    let info = session.info();
    assert_eq!(info.era, McpProtocolEra::Stateless2026);
    assert_eq!(info.protocol_version, STATELESS_PROTOCOL_VERSION);
    assert_eq!(info.server_info["name"], "mock-modern");
    assert!(
        log.notifications().is_empty(),
        "无状态协议不得发送 notifications/initialized"
    );

    let session: Arc<dyn McpSession> = Arc::new(session);
    let manager = DefaultMcpClientManager::new(
        vec![stdio_config(MODERN_SERVER_NAME, McpHandshakeMode::Auto)],
        Arc::new(StaticSessionFactory::new(Arc::clone(&session))),
    )
    .expect("管理器配置合法");

    let tools = manager
        .list_tools(MODERN_SERVER_NAME)
        .await
        .expect("现代协议工具发现应成功");
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].name, ASK_TOOL);

    let list_request = &log.requests_for("tools/list")[0];
    assert_eq!(
        request_meta(list_request, PROTOCOL_VERSION_META_KEY),
        Some(&json!(STATELESS_PROTOCOL_VERSION))
    );
    assert_eq!(
        request_meta(list_request, CLIENT_INFO_META_KEY).and_then(|info| info.get("name")),
        Some(&json!("opencreative-modern-test"))
    );
    assert!(
        request_meta(list_request, CLIENT_CAPABILITIES_META_KEY).is_some(),
        "无状态请求必须携带 clientCapabilities"
    );

    let (_cancel_tx, cancel_rx) = cancel_channel();
    let result = manager
        .call_tool(
            MODERN_SERVER_NAME,
            ASK_TOOL,
            json!({"question": "天气如何？"}),
            cancel_rx,
        )
        .await
        .expect("MRTR 调用应完成");
    assert_eq!(result.content, "answered:天气如何？");
    assert!(!result.is_error);

    let calls = log.requests_for("tools/call");
    assert_eq!(calls.len(), 2, "应进行一次 input_required 重试");
    assert!(calls[0].pointer("/params/inputResponses").is_none());
    assert_eq!(
        calls[1].pointer("/params/requestState"),
        Some(&json!(REQUEST_STATE))
    );
    assert_eq!(
        calls[1].pointer("/params/inputResponses/approval/roots"),
        Some(&json!([]))
    );
    assert_eq!(
        calls[1].pointer("/params/arguments/question"),
        Some(&json!("天气如何？"))
    );
    assert_eq!(
        request_meta(&calls[1], PROTOCOL_VERSION_META_KEY),
        Some(&json!(STATELESS_PROTOCOL_VERSION))
    );
    assert!(log.notifications().is_empty());
    mock_task.abort();
}

#[tokio::test]
async fn mcp_tool_runs_through_shared_approval_pipeline() {
    let root = temp_root("opencreative-mcp-test");
    let (repositories, session_id) = setup_session(&root).await;
    let claim = repositories
        .controllers
        .claim_controller(&session_id, "client-a")
        .await
        .expect("申请 controller");
    let lease_epoch = claim.controller.expect("租约").lease_epoch;

    let ((reader, writer), log, mock_task) = spawn_stdio_mock(legacy_stdio_handler);
    let session = RmcpSession::connect_io(
        reader,
        writer,
        session_options(McpHandshakeMode::Legacy, "opencreative-e2e-test"),
        common::mcp::noop_sink(),
    )
    .await
    .expect("legacy mock 会话应建立");
    let session: Arc<dyn McpSession> = Arc::new(session);
    let manager: Arc<dyn McpClientManager> = Arc::new(
        DefaultMcpClientManager::new(
            vec![stdio_config(MOCK_SERVER_NAME, McpHandshakeMode::Legacy)],
            Arc::new(StaticSessionFactory::new(Arc::clone(&session))),
        )
        .expect("管理器配置合法"),
    );

    let provider = Arc::new(MockProvider::new(vec![
        tool_response("call_mcp", ECHO_TOOL_FULL, r#"{"text":"hello-mcp"}"#),
        final_response("MCP 调用完成"),
    ]));
    let provider_dyn: Arc<dyn ChatProvider> = provider;
    let service = CoreService::with_provider(
        repositories.clone(),
        TEST_AUTH_TOKEN.to_owned(),
        common::mcp::TEST_CLIENT_VERSION.to_owned(),
        provider_dyn,
    )
    .expect("CoreService 配置应成功");

    let registered = service
        .attach_mcp_tools(manager, &[MOCK_SERVER_NAME.to_owned()])
        .await
        .expect("注册 MCP 工具应成功");
    assert_eq!(
        registered,
        vec![ECHO_TOOL_FULL.to_owned(), FAIL_TOOL_FULL.to_owned()]
    );

    let mut turn_state = initialized_state(&service).await;
    let mut approval_state = initialized_state(&service).await;
    let turn_service = service.clone();
    let turn_session = session_id.clone();
    let turn_task = tokio::spawn(async move {
        let request = RpcRequest::from_params(
            RequestId::Integer(2),
            methods::TURN_START,
            &TurnStartParams {
                attachments: Vec::new(),
                session_id: turn_session,
                client_id: "client-a".to_owned(),
                lease_epoch,
                prompt: "调用 MCP echo 工具".to_owned(),
            },
        )
        .expect("构造 turn 请求");
        turn_service.handle(&mut turn_state, request).await
    });

    let approval_event = wait_for_approval_request(&repositories, &session_id).await;
    assert_eq!(approval_event.payload.get("call_index"), Some(&json!(0)));
    assert!(
        approval_event
            .payload
            .get("arguments_digest")
            .and_then(Value::as_str)
            .is_some_and(|digest| !digest.is_empty()),
        "审批事件应携带参数摘要"
    );
    let approval_id = approval_event
        .payload
        .get("approval_id")
        .and_then(Value::as_str)
        .expect("审批事件应包含 approval_id")
        .to_owned();

    let approval_response = service
        .handle(
            &mut approval_state,
            RpcRequest::from_params(
                RequestId::Integer(2),
                methods::APPROVAL_RESPOND,
                &ApprovalRespondParams {
                    session_id: session_id.clone(),
                    approval_id,
                    client_id: "client-a".to_owned(),
                    lease_epoch,
                    decision: ApprovalDecision::Allow,
                },
            )
            .expect("构造审批响应请求"),
        )
        .await;
    let approval: ApprovalRespondResult =
        serde_json::from_value(approval_response.result.expect("approval.respond 应成功"))
            .expect("解析审批结果");
    assert!(approval.resolved);

    let turn_response = tokio::time::timeout(E2E_TIMEOUT, turn_task)
        .await
        .expect("turn 不应超时")
        .expect("turn 任务可 join");
    let turn_result: TurnStartResult =
        serde_json::from_value(turn_response.result.expect("turn.start 应成功"))
            .expect("解析 turn 结果");
    assert_eq!(turn_result.status, TurnResultStatus::Completed);
    assert_eq!(turn_result.final_response, "MCP 调用完成");

    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息");
    let tool_message = messages
        .iter()
        .find(|message| message.role == MessageRole::Tool)
        .expect("应写入 MCP 工具结果消息");
    assert_eq!(tool_message.content, "echo:hello-mcp");
    assert_eq!(tool_message.tool_call_id.as_deref(), Some("call_mcp"));

    let events = repositories
        .events
        .list_events(&session_id, 0, 100)
        .await
        .expect("读取事件");
    let kinds: Vec<EventKind> = events.events.iter().map(|event| event.kind).collect();
    assert!(kinds.contains(&EventKind::ApprovalRequested));
    assert!(kinds.contains(&EventKind::ApprovalResolved));
    assert!(kinds.contains(&EventKind::TurnCompleted));

    let calls = log.requests_for("tools/call");
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].pointer("/params/name"), Some(&json!(ECHO_TOOL)));
    assert_eq!(
        calls[0].pointer("/params/arguments/text"),
        Some(&json!("hello-mcp"))
    );
    mock_task.abort();
}
