//! Harness RPC 端到端测试：turn/approval 交互与 session.compact 上下文投影。

mod common;

use std::fs;
use std::sync::Arc;
use std::time::Duration;

use common::harness_support::{final_response, tool_response};
use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::CoreService;
use oc_core::domain::models::MessageDraft;
use oc_core::harness::{ChatProvider, HarnessSettings};
use oc_protocol::{
    ApprovalDecision, ApprovalRespondParams, ApprovalRespondResult, EventKind, MessageRole,
    RequestId, RpcRequest, SessionCompactParams, SessionCompactResult, TurnResultStatus,
    TurnStartParams, TurnStartResult, methods, tools,
};

#[tokio::test]
async fn rpc_turn_waits_for_approval_response_then_writes_file() {
    let root = temp_root("opencreative-harness-rpc");
    let (repositories, session_id) = setup_session(&root).await;
    let claim = repositories
        .controllers
        .claim_controller(&session_id, "client-a")
        .await
        .expect("申请 controller");
    let lease_epoch = claim.controller.expect("租约").lease_epoch;

    let provider = Arc::new(oc_core::harness::MockProvider::new(vec![
        tool_response(
            "call_write",
            tools::WRITE_FILE,
            r#"{"path":"approved.txt","content":"ok"}"#,
        ),
        final_response("写入完成"),
    ]));
    let provider_dyn: Arc<dyn ChatProvider> = provider;
    let service = CoreService::with_provider(
        repositories.clone(),
        TEST_AUTH_TOKEN.to_owned(),
        "0.1.0".to_owned(),
        provider_dyn,
    )
    .expect("CoreService 配置");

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
                prompt: "创建 approved.txt".to_owned(),
            },
        )
        .expect("turn 请求");
        turn_service.handle(&mut turn_state, request).await
    });

    let approval_id = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let events = repositories
                .events
                .list_events(&session_id, 0, 100)
                .await
                .expect("读取事件");
            if let Some(event) = events
                .events
                .iter()
                .find(|event| event.kind == EventKind::ApprovalRequested)
                && let Some(approval_id) = event
                    .payload
                    .get("approval_id")
                    .and_then(serde_json::Value::as_str)
            {
                return approval_id.to_owned();
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("等待审批事件不应超时");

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
            .expect("审批请求"),
        )
        .await;
    let approval: ApprovalRespondResult =
        serde_json::from_value(approval_response.result.expect("approval.respond 应成功"))
            .expect("审批结果");
    assert!(approval.resolved);

    let turn_response = tokio::time::timeout(Duration::from_secs(3), turn_task)
        .await
        .expect("turn 不能超时")
        .expect("turn 任务可 join");
    let turn_result: TurnStartResult =
        serde_json::from_value(turn_response.result.expect("turn.start 应成功"))
            .expect("turn 结果");
    assert_eq!(turn_result.status, TurnResultStatus::Completed);
    assert_eq!(turn_result.final_response, "写入完成");
    assert_eq!(
        fs::read_to_string(root.join("project").join("approved.txt")).expect("读取写入文件"),
        "ok"
    );
}

#[tokio::test]
async fn rpc_compact_summarizes_old_messages_and_projects_context_for_next_turn() {
    let root = temp_root("opencreative-harness-rpc");
    let (repositories, session_id) = setup_session(&root).await;
    let claim = repositories
        .controllers
        .claim_controller(&session_id, "client-a")
        .await
        .expect("申请 controller");
    let lease_epoch = claim.controller.expect("租约").lease_epoch;

    let long_old = "旧".repeat(200);
    repositories
        .messages
        .append_message(MessageDraft::text(
            &session_id,
            MessageRole::User,
            format!("旧问题：{long_old}"),
        ))
        .await
        .expect("写入旧用户消息");
    repositories
        .messages
        .append_message(MessageDraft::text(
            &session_id,
            MessageRole::Assistant,
            format!("旧回答：{long_old}"),
        ))
        .await
        .expect("写入旧助手消息");
    let kept_user = repositories
        .messages
        .append_message(MessageDraft::text(
            &session_id,
            MessageRole::User,
            "保留消息三",
        ))
        .await
        .expect("写入保留用户消息");
    repositories
        .messages
        .append_message(MessageDraft::text(
            &session_id,
            MessageRole::Assistant,
            "保留消息四",
        ))
        .await
        .expect("写入保留助手消息");

    let provider = Arc::new(oc_core::harness::MockProvider::new(vec![
        final_response("历史摘要"),
        final_response("继续完成"),
    ]));
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let settings = HarnessSettings {
        auto_compact: false,
        context_window_tokens: 1_000,
        reserve_tokens: 100,
        keep_recent_tokens: 20,
        max_compaction_input_chars: 8_000,
        ..HarnessSettings::default()
    };
    let service = CoreService::with_provider_and_settings(
        repositories.clone(),
        TEST_AUTH_TOKEN.to_owned(),
        "0.1.0".to_owned(),
        provider_dyn,
        settings,
    )
    .expect("CoreService 配置");
    let mut state = initialized_state(&service).await;

    let compact_response = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(2),
                methods::SESSION_COMPACT,
                &SessionCompactParams {
                    session_id: session_id.clone(),
                    client_id: "client-a".to_owned(),
                    lease_epoch,
                    instructions: Some("保留任务目标".to_owned()),
                },
            )
            .expect("压缩请求"),
        )
        .await;
    let compacted: SessionCompactResult =
        serde_json::from_value(compact_response.result.expect("session.compact 应成功"))
            .expect("压缩结果");
    assert!(compacted.compacted);
    assert_eq!(compacted.summary, "历史摘要");
    assert_eq!(
        compacted.first_kept_message_id.as_deref(),
        Some(kept_user.id.as_str())
    );
    assert!(compacted.tokens_before > 0);

    let raw_messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息");
    assert_eq!(raw_messages.len(), 4);
    assert_eq!(
        repositories
            .compactions
            .latest_compaction(&session_id)
            .await
            .expect("读取压缩记录")
            .map(|compaction| compaction.summary),
        Some("历史摘要".to_owned())
    );
    let events_after_compact = repositories
        .events
        .list_events(&session_id, 0, 100)
        .await
        .expect("读取事件");
    assert!(
        events_after_compact
            .events
            .iter()
            .any(|event| event.kind == EventKind::ContextCompacted)
    );

    let turn_response = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(3),
                methods::TURN_START,
                &TurnStartParams {
                    attachments: Vec::new(),
                    session_id: session_id.clone(),
                    client_id: "client-a".to_owned(),
                    lease_epoch,
                    prompt: "继续".to_owned(),
                },
            )
            .expect("turn 请求"),
        )
        .await;
    let turn_result: TurnStartResult =
        serde_json::from_value(turn_response.result.expect("turn.start 应成功"))
            .expect("turn 结果");
    assert_eq!(turn_result.final_response, "继续完成");

    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 2);
    assert!(requests[0].tools.is_empty(), "摘要请求不应携带工具声明");
    let projected = &requests[1].messages;
    assert!(projected.iter().any(|message| {
        message
            .text()
            .as_deref()
            .is_some_and(|content| content.contains("历史摘要"))
    }));
    assert!(
        projected
            .iter()
            .any(|message| { message.text().as_deref() == Some("保留消息三") })
    );
    assert!(!projected.iter().any(|message| {
        message
            .text()
            .as_deref()
            .is_some_and(|content| content.contains("旧问题"))
    }));
}
