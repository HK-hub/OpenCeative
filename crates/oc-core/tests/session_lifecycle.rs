//! 会话生命周期 RPC 契约：`/cd`（cwd 更新）、归档、软删除与列表投影。

mod common;

use std::fs;

use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::CoreService;
use oc_protocol::{
    JsonRpcErrorCode, RequestId, RpcRequest, RpcResponse, SessionArchiveParams,
    SessionArchiveResult, SessionDeleteParams, SessionDeleteResult, SessionListResult,
    SessionUpdateParams, SessionUpdateResult, methods,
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
) -> u64 {
    let response = call(
        service,
        state,
        1,
        methods::SESSION_CONTROLLER_CLAIM,
        json!({ "session_id": session_id, "client_id": "client-a" }),
    )
    .await;
    let claimed: oc_protocol::ControllerClaimResult = ok(response);
    claimed.controller.expect("controller").lease_epoch
}

#[tokio::test]
async fn session_update_cwd_archived_and_delete_lifecycle() {
    let root = temp_root("oc-session-lifecycle");
    let (repositories, session_id) = setup_session(&root).await;
    let new_cwd = root.join("moved");
    fs::create_dir_all(&new_cwd).expect("创建目录");
    let service = CoreService::new(repositories.clone(), TEST_AUTH_TOKEN, "test").expect("服务");
    let mut state = initialized_state(&service).await;
    let epoch = claim_controller(&service, &mut state, &session_id).await;

    let invalid: RpcResponse = call(
        &service,
        &mut state,
        2,
        methods::SESSION_UPDATE,
        json!({
            "session_id": session_id,
            "client_id": "client-a",
            "lease_epoch": epoch,
            "cwd": root.join("missing").to_string_lossy()
        }),
    )
    .await;
    assert_eq!(
        invalid.error.as_ref().map(|error| error.code),
        Some(JsonRpcErrorCode::INVALID_PARAMS)
    );

    let changed: SessionUpdateResult = ok(call(
        &service,
        &mut state,
        3,
        methods::SESSION_UPDATE,
        serde_json::to_value(SessionUpdateParams {
            session_id: session_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            title: None,
            mode: None,
            agent_profile: None,
            clear_agent_profile: false,
            cwd: Some(new_cwd.to_string_lossy().into_owned()),
            additional_dirs: None,
        })
        .expect("参数"),
    )
    .await);
    assert_eq!(
        fs::canonicalize(&changed.session.cwd).expect("规范化新目录"),
        fs::canonicalize(&new_cwd).expect("规范化期望目录")
    );

    let archived: SessionArchiveResult = ok(call(
        &service,
        &mut state,
        4,
        methods::SESSION_ARCHIVE,
        serde_json::to_value(SessionArchiveParams {
            session_id: session_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            archived: true,
        })
        .expect("参数"),
    )
    .await);
    assert!(archived.archived);
    let list: SessionListResult =
        ok(call(&service, &mut state, 5, methods::SESSION_LIST, json!({})).await);
    assert_eq!(list.archived_session_ids, vec![session_id.clone()]);

    let deleted: SessionDeleteResult = ok(call(
        &service,
        &mut state,
        6,
        methods::SESSION_DELETE,
        serde_json::to_value(SessionDeleteParams {
            session_id: session_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
        })
        .expect("参数"),
    )
    .await);
    assert!(deleted.deleted);

    let list_after: SessionListResult =
        ok(call(&service, &mut state, 7, methods::SESSION_LIST, json!({})).await);
    assert!(list_after.sessions.is_empty());
    assert!(list_after.archived_session_ids.is_empty());
    let missing = call(
        &service,
        &mut state,
        8,
        methods::SESSION_GET,
        json!({ "session_id": session_id }),
    )
    .await;
    assert_eq!(
        missing.error.as_ref().map(|error| error.code),
        Some(JsonRpcErrorCode::NOT_FOUND)
    );
    let events = repositories
        .events
        .list_events(&deleted.session_id, 0, 100)
        .await
        .expect("审计事件保留");
    assert!(
        events
            .events
            .iter()
            .any(|event| event.kind == oc_protocol::EventKind::SessionDeleted)
    );
}
