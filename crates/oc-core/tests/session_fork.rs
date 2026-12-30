//! 会话分叉集成测试：消息/待办复制、事件血缘、标题与权限校验、独立性。

mod common;

use std::sync::Arc;

use common::goal_support::{build_harness, call_rpc, claim};
use common::harness_support::{final_response, tool_response};
use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::harness::{HarnessSettings, MockProvider, StateMachineAgentLoop};
use oc_core::{CoreService, StoreError};
use oc_protocol::{
    CreateSessionParams, EventKind, JsonRpcErrorCode, SessionCreateResult, SessionForkParams,
    methods, tools,
};

async fn fork(
    service: &CoreService,
    state: &mut oc_core::ConnectionState,
    id: i64,
    params: SessionForkParams,
) -> oc_protocol::RpcResponse {
    call_rpc(
        service,
        state,
        id,
        methods::SESSION_FORK,
        serde_json::to_value(params).expect("序列化参数"),
    )
    .await
}

#[tokio::test]
async fn session_fork_copies_transcript_and_todos_with_lineage_event() {
    let root = temp_root("oc-fork-main");
    let (repositories, source_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call-todo",
            tools::TODO_WRITE,
            r#"{"items":[{"content":"任务一","status":"in_progress"}]}"#,
        ),
        final_response("已完成第一轮"),
    ]));
    let harness = build_harness(
        &repositories,
        Arc::clone(&provider),
        HarnessSettings::default(),
    );
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&source_id, "开始任务".to_owned(), rx)
        .await
        .expect("源会话 turn 完成");

    let service = CoreService::with_provider(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "test",
        Arc::new(MockProvider::new(Vec::new())),
    )
    .expect("CoreService");
    let mut state = initialized_state(&service).await;
    let epoch = claim(&repositories, &source_id, "client-a").await;
    let source = repositories
        .sessions
        .get_session(&source_id)
        .await
        .expect("读取源会话")
        .expect("源会话存在");

    let denied = fork(
        &service,
        &mut state,
        1,
        SessionForkParams {
            source_session_id: source_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch + 1,
            title: None,
            up_to_message_id: None,
        },
    )
    .await;
    assert_eq!(
        denied.error.expect("过期 epoch 应拒绝").code,
        JsonRpcErrorCode::UNAUTHORIZED
    );

    let response = fork(
        &service,
        &mut state,
        2,
        SessionForkParams {
            source_session_id: source_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            title: None,
            up_to_message_id: None,
        },
    )
    .await;
    assert!(response.error.is_none(), "分叉应成功：{:?}", response.error);
    let result: SessionCreateResult =
        serde_json::from_value(response.result.expect("结果")).expect("解析结果");
    let forked = result.session;
    assert_ne!(forked.id, source_id);
    assert_eq!(forked.title, "test (fork)");
    assert_eq!(forked.project_id, source.project_id);
    assert_eq!(forked.mode, source.mode);
    assert_eq!(forked.cwd, source.cwd);
    assert_eq!(forked.delegation_depth, 0);
    assert!(forked.controller.is_none());

    let source_messages = repositories
        .messages
        .list_messages(&source_id)
        .await
        .expect("源消息");
    let forked_messages = repositories
        .messages
        .list_messages(&forked.id)
        .await
        .expect("分叉消息");
    assert_eq!(forked_messages.len(), source_messages.len());
    for (source, copied) in source_messages.iter().zip(&forked_messages) {
        assert_ne!(copied.id, source.id);
        assert_eq!(copied.session_id, forked.id);
        assert_eq!(copied.role, source.role);
        assert_eq!(copied.content, source.content);
        assert_eq!(copied.tool_call_id, source.tool_call_id);
        assert_eq!(copied.tool_calls, source.tool_calls);
    }
    let source_todos = repositories.todos.list(&source_id).await.expect("源待办");
    let forked_todos = repositories.todos.list(&forked.id).await.expect("分叉待办");
    assert_eq!(forked_todos, source_todos);
    assert!(!forked_todos.is_empty());

    let events = repositories
        .events
        .list_events(&forked.id, 0, 50)
        .await
        .expect("分叉事件")
        .events;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, EventKind::SessionCreated);
    assert_eq!(events[0].payload["forked_from_session_id"], source_id);
    assert_eq!(events[0].payload["title"], "test (fork)");

    let empty_title = fork(
        &service,
        &mut state,
        3,
        SessionForkParams {
            source_session_id: source_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            title: Some("   ".to_owned()),
            up_to_message_id: None,
        },
    )
    .await;
    assert_eq!(
        empty_title.error.expect("空标题应拒绝").code,
        JsonRpcErrorCode::INVALID_PARAMS
    );

    let custom = fork(
        &service,
        &mut state,
        4,
        SessionForkParams {
            source_session_id: source_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            title: Some("实验分支".to_owned()),
            up_to_message_id: None,
        },
    )
    .await;
    let custom_result: SessionCreateResult =
        serde_json::from_value(custom.result.expect("结果")).expect("解析结果");
    assert_eq!(custom_result.session.title, "实验分支");

    let child = repositories
        .sessions
        .create_subagent_session(&source_id, "子代理".to_owned())
        .await
        .expect("创建子代理会话");
    let child_fork = fork(
        &service,
        &mut state,
        5,
        SessionForkParams {
            source_session_id: child.id,
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            title: None,
            up_to_message_id: None,
        },
    )
    .await;
    assert_eq!(
        child_fork.error.expect("子代理会话不可分叉").code,
        JsonRpcErrorCode::INVALID_PARAMS
    );
}

#[tokio::test]
async fn forked_session_continues_independently_and_preserves_worktree() {
    let root = temp_root("oc-fork-independent");
    let (repositories, source_id) = setup_session(&root).await;
    let project = repositories
        .projects
        .list_projects()
        .await
        .expect("项目列表")
        .into_iter()
        .next()
        .expect("项目");
    let worktree_session = repositories
        .sessions
        .create_session(CreateSessionParams {
            project_id: project.id,
            title: "worktree 会话".to_owned(),
            mode: None,
            agent_profile: None,
            cwd: None,
            worktree: Some(oc_protocol::WorktreeRef {
                branch: "oc-wt/fork".to_owned(),
                base_branch: "main".to_owned(),
                path: project.path.clone(),
            }),
        })
        .await
        .expect("创建 worktree 会话");
    let forked = repositories
        .sessions
        .fork_session(&worktree_session.id, None, None)
        .await
        .expect("分叉 worktree 会话");
    assert_eq!(forked.worktree, worktree_session.worktree);
    assert_eq!(forked.title, "worktree 会话 (fork)");

    let source_before = repositories
        .messages
        .list_messages(&source_id)
        .await
        .expect("源消息")
        .len();
    let provider = Arc::new(MockProvider::new(vec![final_response("分叉会话回复")]));
    let harness = build_harness(
        &repositories,
        Arc::clone(&provider),
        HarnessSettings::default(),
    );
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&forked.id, "继续对话".to_owned(), rx)
        .await
        .expect("分叉会话 turn 完成");
    let forked_messages = repositories
        .messages
        .list_messages(&forked.id)
        .await
        .expect("分叉消息");
    let source_after = repositories
        .messages
        .list_messages(&source_id)
        .await
        .expect("源消息")
        .len();
    assert_eq!(source_after, source_before, "源会话消息不受分叉影响");
    assert_eq!(forked_messages.len(), 2, "空分叉会话继续后仅包含新消息");
}

#[tokio::test]
async fn session_fork_honors_optional_message_boundary() {
    let root = temp_root("oc-fork-boundary");
    let (repositories, source_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call-todo",
            tools::TODO_WRITE,
            r#"{"items":[{"content":"任务","status":"pending"}]}"#,
        ),
        final_response("完成"),
    ]));
    let harness = build_harness(
        &repositories,
        Arc::clone(&provider),
        HarnessSettings::default(),
    );
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&source_id, "开始".to_owned(), rx)
        .await
        .expect("turn 完成");
    let messages = repositories
        .messages
        .list_messages(&source_id)
        .await
        .expect("源消息");
    assert!(messages.len() >= 3, "应包含用户/工具/助手消息");
    let boundary = messages[1].id.clone();
    let forked = repositories
        .sessions
        .fork_session(&source_id, Some("边界分支".to_owned()), Some(boundary))
        .await
        .expect("按边界分叉");
    let copied = repositories
        .messages
        .list_messages(&forked.id)
        .await
        .expect("分叉消息");
    assert_eq!(copied.len(), 2);
    assert_eq!(copied[0].content, messages[0].content);
    assert_eq!(copied[1].content, messages[1].content);
    assert_eq!(copied[1].role, messages[1].role);

    let invalid = repositories
        .sessions
        .fork_session(&source_id, None, Some("missing-message".to_owned()))
        .await;
    assert!(matches!(invalid, Err(StoreError::InvalidData(_))));
    assert_eq!(
        repositories
            .sessions
            .list_sessions()
            .await
            .expect("会话列表")
            .len(),
        2,
        "失败分叉必须回滚，不留下会话行"
    );
}
