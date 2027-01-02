//! `session.create/update/fork` 多根工作区契约测试。

mod common;

use std::fs;

use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::{CoreService, SqliteDatabase};
use oc_protocol::{
    ControllerClaimResult, CreateSessionParams, EventKind, JsonRpcErrorCode, RequestId, RpcRequest,
    RpcResponse, SessionCreateResult, SessionUpdateResult, methods,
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

async fn claim_epoch(
    service: &CoreService,
    state: &mut oc_core::ConnectionState,
    session_id: &str,
) -> u64 {
    let result: ControllerClaimResult = ok(call(
        service,
        state,
        1,
        methods::SESSION_CONTROLLER_CLAIM,
        json!({"session_id": session_id, "client_id": "client-a"}),
    )
    .await);
    result.controller.expect("应取得 controller").lease_epoch
}

fn canonical(path: &std::path::Path) -> String {
    fs::canonicalize(path)
        .expect("规范化测试路径")
        .to_string_lossy()
        .into_owned()
}

#[tokio::test]
async fn session_additional_dirs_validate_persist_and_inherit_on_fork() {
    let root = temp_root("oc-additional-dirs");
    let (repositories, baseline_id) = setup_session(&root).await;
    let baseline = repositories
        .sessions
        .get_session(&baseline_id)
        .await
        .expect("读取会话")
        .expect("会话存在");
    let project_id = baseline.project_id;
    let main_cwd = std::path::PathBuf::from(&baseline.cwd);
    let extra_a = root.join("extra-a");
    let extra_b = root.join("extra-b");
    let file = root.join("not-a-dir.txt");
    fs::create_dir_all(&extra_a).expect("创建附加目录 A");
    fs::create_dir_all(&extra_b).expect("创建附加目录 B");
    fs::write(&file, "file").expect("写入普通文件");
    let extra_a_text = canonical(&extra_a);
    let extra_b_text = canonical(&extra_b);
    let service = CoreService::new(repositories.clone(), TEST_AUTH_TOKEN, "test").expect("服务");
    let mut state = initialized_state(&service).await;

    let created: SessionCreateResult = ok(call(
        &service,
        &mut state,
        2,
        methods::SESSION_CREATE,
        serde_json::to_value(CreateSessionParams {
            project_id: project_id.clone(),
            title: "多根工作区".to_owned(),
            mode: None,
            agent_profile: None,
            cwd: None,
            additional_dirs: vec![
                extra_a_text.clone(),
                extra_a_text.clone(),
                canonical(&main_cwd),
            ],
            worktree: None,
        })
        .expect("参数"),
    )
    .await);
    assert_eq!(created.session.additional_dirs, vec![extra_a_text.clone()]);
    let created_events = repositories
        .events
        .list_events(&created.session.id, 0, 100)
        .await
        .expect("读取事件")
        .events;
    let created_event = created_events
        .iter()
        .find(|event| event.kind == EventKind::SessionCreated)
        .expect("SessionCreated");
    assert_eq!(
        created_event.payload["additional_dirs"],
        json!([extra_a_text.clone()])
    );

    let child = repositories
        .sessions
        .create_subagent_session(&created.session.id, "子代理".to_owned())
        .await
        .expect("创建子代理");
    assert_eq!(child.additional_dirs, vec![extra_a_text.clone()]);

    let epoch = claim_epoch(&service, &mut state, &created.session.id).await;
    let updated: SessionUpdateResult = ok(call(
        &service,
        &mut state,
        3,
        methods::SESSION_UPDATE,
        json!({
            "session_id": created.session.id,
            "client_id": "client-a",
            "lease_epoch": epoch,
            "additional_dirs": [
                extra_b_text.clone(),
                extra_a_text.clone(),
                canonical(&main_cwd)
            ]
        }),
    )
    .await);
    assert_eq!(
        updated.session.additional_dirs,
        vec![extra_b_text.clone(), extra_a_text.clone()]
    );
    let updated_events = repositories
        .events
        .list_events(&created.session.id, 0, 100)
        .await
        .expect("读取事件")
        .events;
    let updated_event = updated_events
        .iter()
        .rev()
        .find(|event| event.kind == EventKind::SessionUpdated)
        .expect("SessionUpdated");
    assert_eq!(
        updated_event.payload["additional_dirs"],
        json!([extra_b_text.clone(), extra_a_text.clone()])
    );

    let missing = call(
        &service,
        &mut state,
        4,
        methods::SESSION_UPDATE,
        json!({
            "session_id": created.session.id,
            "client_id": "client-a",
            "lease_epoch": epoch,
            "additional_dirs": [root.join("missing").to_string_lossy()]
        }),
    )
    .await;
    assert_eq!(
        missing.error.as_ref().map(|error| error.code),
        Some(JsonRpcErrorCode::INVALID_PARAMS)
    );

    let not_dir = call(
        &service,
        &mut state,
        5,
        methods::SESSION_UPDATE,
        json!({
            "session_id": created.session.id,
            "client_id": "client-a",
            "lease_epoch": epoch,
            "additional_dirs": [file.to_string_lossy()]
        }),
    )
    .await;
    assert_eq!(
        not_dir.error.as_ref().map(|error| error.code),
        Some(JsonRpcErrorCode::INVALID_PARAMS)
    );

    let too_many = vec![extra_a_text.clone(); 33];
    let overflow = call(
        &service,
        &mut state,
        6,
        methods::SESSION_UPDATE,
        json!({
            "session_id": created.session.id,
            "client_id": "client-a",
            "lease_epoch": epoch,
            "additional_dirs": too_many
        }),
    )
    .await;
    assert_eq!(
        overflow.error.as_ref().map(|error| error.code),
        Some(JsonRpcErrorCode::INVALID_PARAMS)
    );

    let forked: SessionCreateResult = ok(call(
        &service,
        &mut state,
        7,
        methods::SESSION_FORK,
        json!({
            "source_session_id": created.session.id,
            "client_id": "client-a",
            "lease_epoch": epoch
        }),
    )
    .await);
    assert_eq!(
        forked.session.additional_dirs,
        vec![extra_b_text, extra_a_text]
    );

    drop(service);
    drop(repositories);
    let reopened = SqliteDatabase::open(root.join("core.db"))
        .await
        .expect("重开数据库")
        .repositories();
    let persisted = reopened
        .sessions
        .get_session(&created.session.id)
        .await
        .expect("读取会话")
        .expect("会话持久化");
    assert_eq!(
        persisted.additional_dirs,
        vec![canonical(&extra_b), canonical(&extra_a)]
    );
}

#[tokio::test]
async fn session_create_rejects_invalid_additional_dir() {
    let root = temp_root("oc-additional-dirs-invalid");
    let (repositories, session_id) = setup_session(&root).await;
    let session = repositories
        .sessions
        .get_session(&session_id)
        .await
        .expect("读取会话")
        .expect("会话存在");
    let service = CoreService::new(repositories, TEST_AUTH_TOKEN, "test").expect("服务");
    let mut state = initialized_state(&service).await;
    let response = call(
        &service,
        &mut state,
        1,
        methods::SESSION_CREATE,
        json!({
            "project_id": session.project_id,
            "title": "无效附加目录",
            "additional_dirs": [root.join("missing").to_string_lossy()]
        }),
    )
    .await;
    assert_eq!(
        response.error.as_ref().map(|error| error.code),
        Some(JsonRpcErrorCode::INVALID_PARAMS)
    );
}
