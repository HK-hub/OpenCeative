//! WP-5 集成测试：Todo 持久化、事件、RPC 与模型上下文注入。

mod common;

use std::sync::Arc;

use common::harness_support::{final_response, tool_response};
use common::{TEST_AUTH_TOKEN, initialized_state, setup_session};
use oc_core::harness::{ChatProvider, MockProvider};
use oc_core::{CoreService, SqliteDatabase};
use oc_protocol::{
    EventKind, RequestId, RpcRequest, SessionIdParams, TodoItem, TodoListResult, TodoStatus,
    TurnStartParams, TurnStartResult, methods, tools,
};

#[tokio::test]
async fn todo_write_persists_event_and_injects_next_model_step() {
    let root = common::temp_root("oc-todo-turn");
    let (repositories, session_id) = setup_session(&root).await;
    let claim = repositories
        .controllers
        .claim_controller(&session_id, "client-a")
        .await
        .expect("申请 controller");
    let lease_epoch = claim.controller.expect("租约").lease_epoch;
    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call_todo",
            tools::TODO_WRITE,
            r#"{"items":[{"content":"检查实现","status":"in_progress","active_form":"正在检查实现"}]}"#,
        ),
        final_response("完成"),
    ]));
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let service = CoreService::with_provider(
        repositories.clone(),
        TEST_AUTH_TOKEN.to_owned(),
        "0.1.0".to_owned(),
        provider_dyn,
    )
    .expect("创建 Core");
    let mut state = initialized_state(&service).await;
    let response = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(2),
                methods::TURN_START,
                &TurnStartParams {
                    attachments: Vec::new(),
                    session_id: session_id.clone(),
                    client_id: "client-a".to_owned(),
                    lease_epoch,
                    prompt: "更新待办".to_owned(),
                },
            )
            .expect("turn 请求"),
        )
        .await;
    let result: TurnStartResult =
        serde_json::from_value(response.result.expect("turn 结果")).expect("解析 turn");
    assert_eq!(result.final_response, "完成");

    let stored = repositories
        .todos
        .list(&session_id)
        .await
        .expect("读取待办");
    assert_eq!(
        stored,
        vec![TodoItem {
            content: "检查实现".to_owned(),
            status: TodoStatus::InProgress,
            active_form: Some("正在检查实现".to_owned()),
        }]
    );
    let events = repositories
        .events
        .list_events(&session_id, 0, 100)
        .await
        .expect("读取事件")
        .events;
    assert_eq!(
        events
            .iter()
            .filter(|event| event.kind == EventKind::TodoUpdated)
            .count(),
        1
    );
    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 2);
    assert!(requests[1].messages.iter().any(|message| {
        message.role == oc_core::harness::ChatRole::System
            && message.text().as_deref().is_some_and(|content| {
                content.contains("当前会话待办")
                    && content.contains("检查实现")
                    && content.contains("正在检查实现")
            })
    }));

    let list_response = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(3),
                methods::TODO_LIST,
                &SessionIdParams {
                    session_id: session_id.clone(),
                },
            )
            .expect("todo.list 请求"),
        )
        .await;
    let listed: TodoListResult =
        serde_json::from_value(list_response.result.expect("todo 结果")).expect("解析 todo");
    assert_eq!(listed.items, stored);
}

#[tokio::test]
async fn todo_repository_survives_database_reopen() {
    let root = common::temp_root("oc-todo-restart");
    let path = root.join("core.db");
    let session_id = {
        let database = SqliteDatabase::open(&path).await.expect("打开数据库");
        let repositories = database.repositories();
        let project_dir = root.join("project");
        std::fs::create_dir_all(&project_dir).expect("创建项目");
        let project = repositories
            .projects
            .add_project(
                project_dir.to_string_lossy().into_owned(),
                "todo".to_owned(),
            )
            .await
            .expect("注册项目");
        let session = repositories
            .sessions
            .create_session(oc_protocol::CreateSessionParams {
                project_id: project.id,
                title: "todo".to_owned(),
                mode: None,
                agent_profile: None,
                cwd: None,
                additional_dirs: Vec::new(),
                worktree: None,
            })
            .await
            .expect("创建会话");
        repositories
            .todos
            .replace(
                &session.id,
                vec![TodoItem {
                    content: "重启后保留".to_owned(),
                    status: TodoStatus::Pending,
                    active_form: None,
                }],
            )
            .await
            .expect("写入待办");
        session.id
    };
    let reopened = SqliteDatabase::open(&path).await.expect("重新打开数据库");
    let items = reopened
        .repositories()
        .todos
        .list(&session_id)
        .await
        .expect("读取待办");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].content, "重启后保留");
}
