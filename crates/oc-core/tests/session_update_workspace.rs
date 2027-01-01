//! C0 协议扩展测试：会话元数据更新、历史消息读取与工作区文件搜索。

mod common;

use std::fs;

use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::CoreService;
use oc_core::domain::models::MessageDraft;
use oc_protocol::{
    ControllerClaimParams, ControllerClaimResult, EventKind, JsonRpcErrorCode, MessageRole,
    RequestId, RpcRequest, RpcResponse, SessionIdParams, SessionMessagesResult,
    SessionUpdateResult, WorkspaceSearchParams, WorkspaceSearchResult, methods,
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

async fn claim_controller(
    service: &CoreService,
    state: &mut oc_core::ConnectionState,
    session_id: &str,
    client_id: &str,
) -> u64 {
    let claimed: ControllerClaimResult = ok(call(
        service,
        state,
        1,
        methods::SESSION_CONTROLLER_CLAIM,
        serde_json::to_value(ControllerClaimParams {
            session_id: session_id.to_owned(),
            client_id: client_id.to_owned(),
        })
        .expect("参数"),
    )
    .await);
    assert!(claimed.leased);
    claimed.controller.expect("controller").lease_epoch
}

#[tokio::test]
async fn session_update_requires_controller_and_emits_event() {
    let root = temp_root("oc-session-update");
    let (repositories, session_id) = setup_session(&root).await;
    let service = CoreService::new(repositories.clone(), TEST_AUTH_TOKEN, "test").expect("服务");
    let mut state = initialized_state(&service).await;
    let epoch = claim_controller(&service, &mut state, &session_id, "client-a").await;

    let updated: SessionUpdateResult = ok(call(
        &service,
        &mut state,
        2,
        methods::SESSION_UPDATE,
        json!({
            "session_id": session_id,
            "client_id": "client-a",
            "lease_epoch": epoch,
            "title": "  新标题  ",
            "mode": "work"
        }),
    )
    .await);
    assert_eq!(updated.session.title, "新标题");
    assert_eq!(updated.session.mode, "work");

    let events = repositories
        .events
        .list_events(&session_id, 0, 100)
        .await
        .expect("事件列表");
    let updated_event = events
        .events
        .iter()
        .find(|event| event.kind == EventKind::SessionUpdated)
        .expect("应写入 SessionUpdated 事件");
    assert_eq!(updated_event.payload["title"], json!("新标题"));
    assert_eq!(updated_event.payload["mode"], json!("work"));

    let stale = call(
        &service,
        &mut state,
        3,
        methods::SESSION_UPDATE,
        json!({
            "session_id": session_id,
            "client_id": "client-a",
            "lease_epoch": epoch.saturating_add(9),
            "title": "越权"
        }),
    )
    .await;
    assert_eq!(
        stale.error.as_ref().map(|error| error.code),
        Some(JsonRpcErrorCode::UNAUTHORIZED)
    );

    let empty = call(
        &service,
        &mut state,
        4,
        methods::SESSION_UPDATE,
        json!({
            "session_id": session_id,
            "client_id": "client-a",
            "lease_epoch": epoch
        }),
    )
    .await;
    assert_eq!(
        empty.error.as_ref().map(|error| error.code),
        Some(JsonRpcErrorCode::INVALID_PARAMS)
    );

    let invalid_mode = call(
        &service,
        &mut state,
        5,
        methods::SESSION_UPDATE,
        json!({
            "session_id": session_id,
            "client_id": "client-a",
            "lease_epoch": epoch,
            "mode": "unknown-mode"
        }),
    )
    .await;
    assert_eq!(
        invalid_mode.error.as_ref().map(|error| error.code),
        Some(JsonRpcErrorCode::INVALID_PARAMS)
    );
}

#[tokio::test]
async fn session_messages_returns_persisted_timeline() {
    let root = temp_root("oc-session-messages");
    let (repositories, session_id) = setup_session(&root).await;
    repositories
        .messages
        .append_message(MessageDraft::text(&session_id, MessageRole::User, "你好"))
        .await
        .expect("追加消息");
    let service = CoreService::new(repositories, TEST_AUTH_TOKEN, "test").expect("服务");
    let mut state = initialized_state(&service).await;
    let result: SessionMessagesResult = ok(call(
        &service,
        &mut state,
        10,
        methods::SESSION_MESSAGES,
        serde_json::to_value(SessionIdParams {
            session_id: session_id.clone(),
        })
        .expect("参数"),
    )
    .await);
    assert_eq!(result.messages.len(), 1);
    assert_eq!(result.messages[0].content, "你好");

    let missing = call(
        &service,
        &mut state,
        11,
        methods::SESSION_MESSAGES,
        json!({ "session_id": "missing-session" }),
    )
    .await;
    assert_eq!(
        missing.error.as_ref().map(|error| error.code),
        Some(JsonRpcErrorCode::NOT_FOUND)
    );
}

#[tokio::test]
async fn workspace_search_files_ranks_matches_within_limit() {
    let root = temp_root("oc-workspace-search");
    let (repositories, session_id) = setup_session(&root).await;
    let project = root.join("project");
    fs::create_dir_all(project.join("src/nested")).expect("目录");
    fs::write(project.join("src/main.rs"), "fn main() {}").expect("写文件");
    fs::write(project.join("src/nested/main_helper.rs"), "fn helper() {}").expect("写文件");
    fs::write(project.join("README.md"), "# demo").expect("写文件");
    fs::write(project.join(".gitignore"), "ignored.txt\n").expect("写文件");
    fs::write(project.join("ignored.txt"), "ignored").expect("写文件");
    let service = CoreService::new(repositories, TEST_AUTH_TOKEN, "test").expect("服务");
    let mut state = initialized_state(&service).await;

    let result: WorkspaceSearchResult = ok(call(
        &service,
        &mut state,
        20,
        methods::WORKSPACE_SEARCH_FILES,
        serde_json::to_value(WorkspaceSearchParams {
            session_id: session_id.clone(),
            query: "main".to_owned(),
            limit: Some(10),
        })
        .expect("参数"),
    )
    .await);
    assert_eq!(result.files.len(), 2);
    assert_eq!(result.files[0].path, "src/main.rs");
    assert_eq!(result.files[1].path, "src/nested/main_helper.rs");
    assert!(result.files.iter().all(|file| file.path != "ignored.txt"));

    let limited: WorkspaceSearchResult = ok(call(
        &service,
        &mut state,
        21,
        methods::WORKSPACE_SEARCH_FILES,
        json!({ "session_id": session_id, "query": "", "limit": 1 }),
    )
    .await);
    assert_eq!(limited.files.len(), 1);

    let missing = call(
        &service,
        &mut state,
        22,
        methods::WORKSPACE_SEARCH_FILES,
        json!({ "session_id": "missing-session", "query": "main" }),
    )
    .await;
    assert_eq!(
        missing.error.as_ref().map(|error| error.code),
        Some(JsonRpcErrorCode::NOT_FOUND)
    );
}
