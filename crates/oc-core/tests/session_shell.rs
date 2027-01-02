//! `session.shell` / `session.shell.cancel` 契约测试。

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::CoreService;
use oc_core::harness::policy::{PermissionMode, PermissionSettings};
use oc_core::harness::{HarnessSettings, UnconfiguredProvider};
use oc_protocol::{
    ApprovalDecision, ApprovalRespondParams, ApprovalRespondResult, EventKind, RequestId,
    RpcRequest, RpcResponse, SessionShellCancelParams, SessionShellCancelResult,
    SessionShellParams, SessionShellResult, SessionShellStatus, methods,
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

async fn claim(repositories: &oc_core::Repositories, session_id: &str) -> u64 {
    repositories
        .controllers
        .claim_controller(session_id, "client-a")
        .await
        .expect("申请 controller")
        .controller
        .expect("租约")
        .lease_epoch
}

#[tokio::test]
async fn session_shell_requires_controller_and_persists_completed_event() {
    let root = temp_root("oc-session-shell-success");
    let (repositories, session_id) = setup_session(&root).await;
    let no_lease = CoreService::with_provider_and_settings(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "0.1.0",
        Arc::new(UnconfiguredProvider),
        HarnessSettings {
            permission: PermissionSettings {
                mode: PermissionMode::Bypass,
                ..PermissionSettings::default()
            },
            ..HarnessSettings::default()
        },
    )
    .expect("服务");
    let mut state = initialized_state(&no_lease).await;
    let denied = call(
        &no_lease,
        &mut state,
        1,
        methods::SESSION_SHELL,
        json!({
            "session_id": session_id,
            "client_id": "client-a",
            "lease_epoch": 1,
            "shell_id": "sh-no-lease",
            "command": "echo shell-ok"
        }),
    )
    .await;
    assert!(denied.error.is_some());

    let lease_epoch = claim(&repositories, &session_id).await;
    let result: SessionShellResult = ok(call(
        &no_lease,
        &mut state,
        2,
        methods::SESSION_SHELL,
        serde_json::to_value(SessionShellParams {
            session_id: session_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch,
            shell_id: "sh-success".to_owned(),
            command: "echo shell-ok".to_owned(),
        })
        .expect("参数"),
    )
    .await);
    assert_eq!(result.shell_id, "sh-success");
    assert_eq!(result.status, SessionShellStatus::Completed);
    assert!(
        result.output.contains("shell-ok"),
        "输出：{}",
        result.output
    );

    let events = repositories
        .events
        .list_events(&session_id, 0, 100)
        .await
        .expect("读取事件")
        .events;
    assert!(
        !events
            .iter()
            .any(|event| event.kind == EventKind::ToolCallStarted),
        "Shell 由调用方管理事件，不应出现无完成事件的 Started"
    );
    let completed = events
        .iter()
        .find(|event| event.kind == EventKind::ToolCallCompleted)
        .expect("应写入 ToolCallCompleted");
    assert_eq!(completed.payload["tool_name"], "run_command");
    assert_eq!(completed.payload["status"], "ok");
    assert!(
        completed.payload["arguments"]
            .as_str()
            .is_some_and(|value| value.contains("echo shell-ok"))
    );
    assert!(
        completed.payload["output"]
            .as_str()
            .is_some_and(|value| value.contains("shell-ok"))
    );
}

#[tokio::test]
async fn session_shell_approval_denial_and_cancel_are_reported() {
    let root = temp_root("oc-session-shell-approval");
    let (repositories, session_id) = setup_session(&root).await;
    let lease_epoch = claim(&repositories, &session_id).await;
    let service = CoreService::with_provider_and_settings(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "0.1.0",
        Arc::new(UnconfiguredProvider),
        HarnessSettings::default(),
    )
    .expect("服务");
    let mut state = initialized_state(&service).await;
    let service_task = service.clone();
    let session_task = session_id.clone();
    let task = tokio::spawn(async move {
        let mut task_state = initialized_state(&service_task).await;
        call(
            &service_task,
            &mut task_state,
            10,
            methods::SESSION_SHELL,
            json!({
                "session_id": session_task,
                "client_id": "client-a",
                "lease_epoch": lease_epoch,
                "shell_id": "sh-deny",
                "command": "echo denied"
            }),
        )
        .await
    });
    let (approval_id, approval_session_id, approval_seq) =
        wait_for_approval(&repositories, &session_id, 0).await;
    let resolved: ApprovalRespondResult = ok(call(
        &service,
        &mut state,
        11,
        methods::APPROVAL_RESPOND,
        serde_json::to_value(ApprovalRespondParams {
            session_id: approval_session_id.clone(),
            approval_id,
            client_id: "client-a".to_owned(),
            lease_epoch,
            decision: ApprovalDecision::Deny,
        })
        .expect("参数"),
    )
    .await);
    assert!(resolved.resolved);
    let response = tokio::time::timeout(Duration::from_secs(3), task)
        .await
        .expect("Shell 任务不应超时")
        .expect("Shell 任务可 join");
    let result: SessionShellResult =
        serde_json::from_value(response.result.expect("Shell 应返回结果")).expect("解析结果");
    assert_eq!(result.status, SessionShellStatus::Failed);
    assert!(result.output.contains("拒绝"), "输出：{}", result.output);

    let cancel_service = service.clone();
    let cancel_session = session_id.clone();
    let cancel_task = tokio::spawn(async move {
        let mut task_state = initialized_state(&cancel_service).await;
        call(
            &cancel_service,
            &mut task_state,
            12,
            methods::SESSION_SHELL,
            json!({
                "session_id": cancel_session,
                "client_id": "client-a",
                "lease_epoch": lease_epoch,
                "shell_id": "sh-cancel",
                "command": "echo cancel"
            }),
        )
        .await
    });
    let (_, _, _) = wait_for_approval(&repositories, &session_id, approval_seq).await;
    let cancel: SessionShellCancelResult = ok(call(
        &service,
        &mut state,
        13,
        methods::SESSION_SHELL_CANCEL,
        serde_json::to_value(SessionShellCancelParams {
            session_id: session_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch,
            shell_id: "sh-cancel".to_owned(),
        })
        .expect("参数"),
    )
    .await);
    assert!(cancel.cancel_requested);
    let response = tokio::time::timeout(Duration::from_secs(3), cancel_task)
        .await
        .expect("取消任务不应超时")
        .expect("取消任务可 join");
    let result: SessionShellResult =
        serde_json::from_value(response.result.expect("取响应")).expect("解析结果");
    assert_eq!(result.status, SessionShellStatus::Cancelled);
}

async fn wait_for_approval(
    repositories: &oc_core::Repositories,
    session_id: &str,
    after_seq: u64,
) -> (String, String, u64) {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let events = repositories
                .events
                .list_events(session_id, 0, 200)
                .await
                .expect("读取事件");
            if let Some(event) = events.events.iter().rev().find(|event| {
                event.seq > after_seq
                    && event.kind == EventKind::ApprovalRequested
                    && event.payload["tool_name"] == "run_command"
            }) && let Some(approval_id) = event
                .payload
                .get("approval_id")
                .and_then(serde_json::Value::as_str)
            {
                return (approval_id.to_owned(), session_id.to_owned(), event.seq);
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("等待审批事件不应超时")
}
