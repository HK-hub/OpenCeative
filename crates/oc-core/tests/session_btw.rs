//! `session.btw` 契约测试：上下文复用、无工具、无历史写入与账单记录。

mod common;

use std::sync::Arc;

use common::harness_support::final_response;
use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::CoreService;
use oc_core::domain::models::{MessageDraft, ModelCallKind};
use oc_core::harness::policy::{PermissionMode, PermissionSettings};
use oc_core::harness::{ChatProvider, HarnessSettings, MockProvider, SideQuestionSettings};
use oc_protocol::{
    JsonRpcErrorCode, MessageRole, RequestId, RpcRequest, RpcResponse, SessionBtwParams,
    SessionBtwResult, methods,
};
use serde_json::json;

async fn call(
    service: &CoreService,
    state: &mut oc_core::ConnectionState,
    id: i64,
    method: &str,
    params: serde_json::Value,
) -> RpcResponse {
    service
        .handle(
            state,
            RpcRequest::from_params(RequestId::Integer(id), method, &params).expect("构造请求"),
        )
        .await
}

fn ok<T: serde::de::DeserializeOwned>(response: RpcResponse) -> T {
    assert!(response.error.is_none(), "RPC 应成功：{:?}", response.error);
    serde_json::from_value(response.result.expect("结果")).expect("解析结果")
}

#[tokio::test]
async fn session_btw_uses_context_without_tools_or_history_mutation() {
    let root = temp_root("oc-session-btw");
    let (repositories, session_id) = setup_session(&root).await;
    let lease_epoch = repositories
        .controllers
        .claim_controller(&session_id, "client-a")
        .await
        .expect("申请 controller")
        .controller
        .expect("租约")
        .lease_epoch;
    repositories
        .messages
        .append_message(MessageDraft::text(
            &session_id,
            MessageRole::User,
            "请记住项目代号 Orion。",
        ))
        .await
        .expect("写入用户消息");
    repositories
        .messages
        .append_message(MessageDraft::text(
            &session_id,
            MessageRole::Assistant,
            "已记住 Orion。",
        ))
        .await
        .expect("写入助手消息");
    let messages_before = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息")
        .len();
    let events_before = repositories
        .events
        .list_events(&session_id, 0, 100)
        .await
        .expect("读取事件")
        .events
        .len();

    let provider = Arc::new(MockProvider::new(vec![final_response(
        "项目代号是 Orion。",
    )]));
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let service = CoreService::with_provider_and_settings(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "0.1.0",
        provider_dyn,
        HarnessSettings {
            permission: PermissionSettings {
                mode: PermissionMode::Bypass,
                ..PermissionSettings::default()
            },
            ..HarnessSettings::default()
        },
    )
    .expect("服务");
    let mut state = initialized_state(&service).await;
    let result: SessionBtwResult = ok(call(
        &service,
        &mut state,
        1,
        methods::SESSION_BTW,
        serde_json::to_value(SessionBtwParams {
            session_id: session_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch,
            question: "项目代号是什么？".to_owned(),
        })
        .expect("参数"),
    )
    .await);
    assert_eq!(result.answer, "项目代号是 Orion。");

    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert!(request.tools.is_empty(), "侧问不得暴露工具");
    assert_eq!(request.max_output_tokens, Some(2_048));
    assert!(
        request
            .messages
            .first()
            .and_then(|message| message.text())
            .is_some_and(|system| system.contains("侧问模式"))
    );
    let visible: Vec<String> = request
        .messages
        .iter()
        .filter_map(|message| message.text())
        .collect();
    assert!(visible.iter().any(|text| text.contains("Orion")));
    assert!(visible.iter().any(|text| text.contains("项目代号是什么")));

    assert_eq!(
        repositories
            .messages
            .list_messages(&session_id)
            .await
            .expect("读取消息")
            .len(),
        messages_before,
        "侧问不得写入会话消息"
    );
    assert_eq!(
        repositories
            .events
            .list_events(&session_id, 0, 100)
            .await
            .expect("读取事件")
            .events
            .len(),
        events_before,
        "侧问不得写入会话事件"
    );
    let calls = repositories
        .model_calls
        .list_by_session(&session_id)
        .await
        .expect("读取账单");
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].kind, ModelCallKind::SideQuestion);
}

#[tokio::test]
async fn session_btw_rejects_when_disabled() {
    let root = temp_root("oc-session-btw-disabled");
    let (repositories, session_id) = setup_session(&root).await;
    let lease_epoch = repositories
        .controllers
        .claim_controller(&session_id, "client-a")
        .await
        .expect("申请 controller")
        .controller
        .expect("租约")
        .lease_epoch;
    let service = CoreService::with_provider_and_settings(
        repositories,
        TEST_AUTH_TOKEN,
        "0.1.0",
        Arc::new(MockProvider::new(Vec::new())),
        HarnessSettings {
            side_question: SideQuestionSettings {
                enabled: false,
                ..SideQuestionSettings::default()
            },
            ..HarnessSettings::default()
        },
    )
    .expect("服务");
    let mut state = initialized_state(&service).await;
    let response = call(
        &service,
        &mut state,
        1,
        methods::SESSION_BTW,
        json!({
            "session_id": session_id,
            "client_id": "client-a",
            "lease_epoch": lease_epoch,
            "question": "hi"
        }),
    )
    .await;
    assert_eq!(
        response.error.as_ref().map(|error| error.code),
        Some(JsonRpcErrorCode::INVALID_PARAMS)
    );
}
