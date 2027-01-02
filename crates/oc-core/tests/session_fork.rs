//! 会话分叉集成测试：End 边界、血缘、配置复制、检查点基线与工作区继承。

mod common;

use std::sync::Arc;

use common::goal_support::{call_rpc, claim};
use common::harness_support::final_response;
use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::config_system::{KEY_HARNESS_DEFAULT_MODEL, KEY_PERMISSION_MODE};
use oc_core::harness::{HarnessSettings, MockProvider, StateMachineAgentLoop};
use oc_core::{ConfigScopeType, ConfigWrite, CoreService, Repositories};
use oc_protocol::{
    CheckpointKind, CheckpointWorkspaceStatus, EventKind, JsonRpcErrorCode, SessionCreateResult,
    SessionForkBoundary, SessionForkParams, SessionForkWorkspace, TodoItem, TodoStatus, methods,
    modes,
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

fn params(source_id: &str, epoch: u64) -> SessionForkParams {
    SessionForkParams {
        source_session_id: source_id.to_owned(),
        client_id: "client-a".to_owned(),
        lease_epoch: epoch,
        title: None,
        boundary: SessionForkBoundary::End,
        mode: None,
        agent_profile: None,
        cwd: None,
        model: None,
        permission_mode: None,
        workspace: SessionForkWorkspace::Inherit,
    }
}

async fn set_session_config(
    repositories: &Repositories,
    session_id: &str,
    key: &str,
    value: serde_json::Value,
) {
    repositories
        .configs
        .set_value(ConfigWrite {
            config_key: key.to_owned(),
            scope_type: ConfigScopeType::Session,
            scope_id: session_id.to_owned(),
            value,
            expected_version: None,
            actor: "test".to_owned(),
            reason: Some("seed".to_owned()),
        })
        .await
        .expect("写入会话配置");
}

async fn take_fork_success(
    service: &CoreService,
    state: &mut oc_core::ConnectionState,
    id: i64,
    params: SessionForkParams,
) -> SessionCreateResult {
    let response = fork(service, state, id, params).await;
    assert!(response.error.is_none(), "分叉应成功：{:?}", response.error);
    serde_json::from_value(response.result.expect("结果")).expect("解析结果")
}

#[tokio::test]
async fn session_fork_copies_transcript_lineage_config_and_creates_unsupported_base() {
    let root = temp_root("oc-fork-main");
    let (repositories, source_id) = setup_session(&root).await;
    set_session_config(
        &repositories,
        &source_id,
        KEY_HARNESS_DEFAULT_MODEL,
        serde_json::json!("source-model"),
    )
    .await;
    let provider = Arc::new(MockProvider::new(vec![
        final_response("第一轮回答"),
        final_response("第二轮回答"),
    ]));
    let harness = common::goal_support::build_harness(
        &repositories,
        Arc::clone(&provider),
        HarnessSettings::default(),
    );
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&source_id, "第一轮".to_owned(), rx)
        .await
        .expect("第一轮完成");
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&source_id, "第二轮".to_owned(), rx)
        .await
        .expect("第二轮完成");
    repositories
        .todos
        .replace(
            &source_id,
            vec![TodoItem {
                content: "保留待办".to_owned(),
                status: TodoStatus::Pending,
                active_form: None,
            }],
        )
        .await
        .expect("写入待办");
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
        .expect("源会话")
        .expect("存在");
    let source_messages = repositories
        .messages
        .list_messages(&source_id)
        .await
        .expect("源消息");
    let last_source_message = source_messages.last().expect("最后一条").id.clone();

    let mut request = params(&source_id, epoch);
    request.model = Some("fork-model".to_owned());
    request.permission_mode = Some("plan".to_owned());
    let created = take_fork_success(&service, &mut state, 1, request).await;
    let forked = created.session;
    assert_eq!(forked.title, "test (fork)");
    assert_eq!(forked.project_id, source.project_id);
    assert_eq!(forked.mode, source.mode);
    assert_eq!(forked.cwd, source.cwd);
    assert_eq!(forked.delegation_depth, 0);
    assert!(forked.controller.is_none());
    assert_eq!(
        forked.forked_from_session_id.as_deref(),
        Some(source_id.as_str())
    );
    assert_eq!(
        forked.forked_from_message_id.as_deref(),
        Some(last_source_message.as_str())
    );
    assert!(forked.forked_at_ms.is_some());
    let copied = repositories
        .messages
        .list_messages(&forked.id)
        .await
        .expect("分叉消息");
    assert_eq!(copied.len(), source_messages.len());
    for (source, target) in source_messages.iter().zip(&copied) {
        assert_ne!(target.id, source.id);
        assert_eq!(target.role, source.role);
        assert_eq!(target.content, source.content);
        assert_eq!(target.created_at_ms, source.created_at_ms);
    }
    let todos = repositories.todos.list(&forked.id).await.expect("分叉待办");
    assert_eq!(todos.len(), 1);
    assert_eq!(todos[0].content, "保留待办");
    let model_value = repositories
        .configs
        .get_value(
            KEY_HARNESS_DEFAULT_MODEL,
            ConfigScopeType::Session,
            &forked.id,
        )
        .await
        .expect("读取模型配置")
        .expect("存在模型配置");
    assert_eq!(model_value.value, serde_json::json!("fork-model"));
    let permission = repositories
        .configs
        .get_value(KEY_PERMISSION_MODE, ConfigScopeType::Session, &forked.id)
        .await
        .expect("读取权限配置")
        .expect("存在权限配置");
    assert_eq!(permission.value, serde_json::json!("plan"));
    let checkpoints = repositories
        .checkpoints
        .list(&forked.id)
        .await
        .expect("分叉检查点");
    assert_eq!(checkpoints.len(), 1);
    assert_eq!(checkpoints[0].kind, CheckpointKind::ForkBase);
    assert_eq!(
        checkpoints[0].workspace_status,
        CheckpointWorkspaceStatus::Unsupported
    );
    let events = repositories
        .events
        .list_events(&forked.id, 0, 50)
        .await
        .expect("分叉事件")
        .events;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, EventKind::SessionCreated);
    assert_eq!(events[0].payload["forked_from_session_id"], source_id);
    assert_eq!(events[0].payload["fork_boundary"], "end");
    assert_eq!(events[0].payload["fork_workspace_mode"], "inherit");
}

#[tokio::test]
async fn session_fork_rejects_invalid_overrides_and_subagent_source() {
    let root = temp_root("oc-fork-invalid");
    let (repositories, source_id) = setup_session(&root).await;
    let service = CoreService::with_provider(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "test",
        Arc::new(MockProvider::new(Vec::new())),
    )
    .expect("CoreService");
    let mut state = initialized_state(&service).await;
    let epoch = claim(&repositories, &source_id, "client-a").await;
    let mut bad = params(&source_id, epoch);
    bad.title = Some("   ".to_owned());
    assert_eq!(
        fork(&service, &mut state, 1, bad)
            .await
            .error
            .expect("空标题")
            .code,
        JsonRpcErrorCode::INVALID_PARAMS
    );
    let mut bad_mode = params(&source_id, epoch);
    bad_mode.mode = Some("unknown".to_owned());
    assert_eq!(
        fork(&service, &mut state, 2, bad_mode)
            .await
            .error
            .expect("非法模式")
            .code,
        JsonRpcErrorCode::INVALID_PARAMS
    );
    let mut bad_profile = params(&source_id, epoch);
    bad_profile.agent_profile = Some("missing".to_owned());
    assert_eq!(
        fork(&service, &mut state, 3, bad_profile)
            .await
            .error
            .expect("非法画像")
            .code,
        JsonRpcErrorCode::INVALID_PARAMS
    );
    let mut conflicting_workspace = params(&source_id, epoch);
    conflicting_workspace.workspace = SessionForkWorkspace::NewWorktree { base_branch: None };
    conflicting_workspace.cwd = Some(root.join("project").to_string_lossy().into_owned());
    assert_eq!(
        fork(&service, &mut state, 4, conflicting_workspace)
            .await
            .error
            .expect("cwd 与 worktree 互斥")
            .code,
        JsonRpcErrorCode::INVALID_PARAMS
    );
    let child = repositories
        .sessions
        .create_subagent_session(&source_id, "子代理".to_owned())
        .await
        .expect("子代理会话");
    let child_fork = params(&child.id, epoch);
    assert_eq!(
        fork(&service, &mut state, 5, child_fork)
            .await
            .error
            .expect("子代理拒绝")
            .code,
        JsonRpcErrorCode::INVALID_PARAMS
    );
    assert_eq!(
        repositories
            .sessions
            .list_sessions()
            .await
            .expect("会话列表")
            .len(),
        2,
        "失败分叉不留下目标会话"
    );
}

#[tokio::test]
async fn empty_session_fork_creates_null_anchor_base_and_inherits_worktree_reference() {
    let root = temp_root("oc-fork-empty");
    let (repositories, source_id) = setup_session(&root).await;
    let project = repositories
        .projects
        .list_projects()
        .await
        .expect("项目列表")
        .into_iter()
        .next()
        .expect("项目");
    let source = repositories
        .sessions
        .get_session(&source_id)
        .await
        .expect("源会话")
        .expect("存在");
    let bound = repositories
        .sessions
        .create_session(oc_protocol::CreateSessionParams {
            project_id: project.id,
            title: "worktree 会话".to_owned(),
            mode: Some(modes::CODE.to_owned()),
            agent_profile: None,
            cwd: None,
            additional_dirs: Vec::new(),
            worktree: Some(oc_protocol::WorktreeRef {
                branch: "oc-wt/fork".to_owned(),
                base_branch: "main".to_owned(),
                path: source.cwd.clone(),
            }),
        })
        .await
        .expect("创建 worktree 会话");
    let service = CoreService::with_provider(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "test",
        Arc::new(MockProvider::new(Vec::new())),
    )
    .expect("CoreService");
    let mut state = initialized_state(&service).await;
    let epoch = claim(&repositories, &bound.id, "client-a").await;
    let result = take_fork_success(&service, &mut state, 1, params(&bound.id, epoch)).await;
    assert_eq!(result.session.worktree, bound.worktree);
    assert_eq!(result.session.cwd, bound.cwd);
    assert!(
        repositories
            .worktrees
            .is_path_referenced(&bound.cwd)
            .await
            .expect("引用检查")
    );
    let copied = repositories
        .messages
        .list_messages(&result.session.id)
        .await
        .expect("分叉消息");
    assert!(copied.is_empty());
    let checkpoints = repositories
        .checkpoints
        .list(&result.session.id)
        .await
        .expect("检查点");
    assert_eq!(checkpoints.len(), 1);
    assert_eq!(checkpoints[0].anchor_message_id, None);
    assert_eq!(
        checkpoints[0].workspace_status,
        CheckpointWorkspaceStatus::Unsupported
    );
}

#[tokio::test]
async fn fork_base_reuses_matching_captured_checkpoint_snapshot() {
    let root = temp_root("oc-fork-base");
    let (repositories, source_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![final_response("回答")]));
    let harness = common::goal_support::build_harness(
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
    let service = CoreService::with_provider(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "test",
        Arc::new(MockProvider::new(Vec::new())),
    )
    .expect("CoreService");
    let mut state = initialized_state(&service).await;
    let epoch = claim(&repositories, &source_id, "client-a").await;
    let created = call_rpc(
        &service,
        &mut state,
        1,
        methods::SESSION_CHECKPOINT_CREATE,
        serde_json::to_value(oc_protocol::CheckpointCreateParams {
            session_id: source_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            label: Some("基线".to_owned()),
        })
        .expect("参数"),
    )
    .await;
    let created: oc_protocol::CheckpointCreateResult =
        serde_json::from_value(created.result.expect("结果")).expect("解析");
    let source_checkpoint = repositories
        .checkpoints
        .get(&source_id, &created.checkpoint.id)
        .await
        .expect("读取检查点")
        .expect("存在");
    let forked = take_fork_success(&service, &mut state, 2, params(&source_id, epoch)).await;
    let checkpoints = repositories
        .checkpoints
        .list(&forked.session.id)
        .await
        .expect("分叉检查点");
    let fork_base = checkpoints
        .iter()
        .find(|checkpoint| checkpoint.kind == CheckpointKind::ForkBase)
        .expect("fork_base");
    assert_eq!(
        fork_base.workspace_status,
        CheckpointWorkspaceStatus::Captured
    );
    assert_eq!(fork_base.workspace_ref, source_checkpoint.workspace_ref);
    assert_eq!(
        fork_base.origin_checkpoint_id.as_deref(),
        Some(source_checkpoint.id.as_str())
    );
    assert_eq!(fork_base.file_count, source_checkpoint.file_count);
}
