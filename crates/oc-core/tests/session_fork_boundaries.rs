//! 会话分叉边界与工作区测试：Before/Through、工具配对、隐藏分支、fork-of-fork、NewWorktree。

mod common;

use std::fs;
use std::process::Command;
use std::sync::Arc;

use common::goal_support::{call_rpc, claim};
use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::domain::models::MessageDraft;
use oc_core::harness::MockProvider;
use oc_core::{CoreService, Repositories};
use oc_protocol::{
    CreateSessionParams, JsonRpcErrorCode, MessageRole, SessionCreateResult, SessionForkBoundary,
    SessionForkParams, SessionForkWorkspace, ToolCallSpec, methods,
};

fn params(source_id: &str, epoch: u64, boundary: SessionForkBoundary) -> SessionForkParams {
    SessionForkParams {
        source_session_id: source_id.to_owned(),
        client_id: "client-a".to_owned(),
        lease_epoch: epoch,
        title: None,
        boundary,
        mode: None,
        agent_profile: None,
        cwd: None,
        model: None,
        permission_mode: None,
        workspace: SessionForkWorkspace::Inherit,
    }
}

async fn seed_tool_transcript(repositories: &Repositories, session_id: &str) -> Vec<String> {
    let mut ids = Vec::new();
    let messages = [
        MessageDraft::text(session_id.to_owned(), MessageRole::User, "u1"),
        MessageDraft::assistant(
            session_id.to_owned(),
            "",
            Vec::new(),
            vec![ToolCallSpec {
                id: "call-1".to_owned(),
                name: oc_protocol::tools::LIST_DIR.to_owned(),
                arguments: r#"{"path":"."}"#.to_owned(),
            }],
        ),
        MessageDraft::tool(session_id.to_owned(), "tool result", "call-1"),
        MessageDraft::text(session_id.to_owned(), MessageRole::Assistant, "a1"),
        MessageDraft::text(session_id.to_owned(), MessageRole::User, "u2"),
        MessageDraft::text(session_id.to_owned(), MessageRole::Assistant, "a2"),
    ];
    for draft in messages {
        ids.push(
            repositories
                .messages
                .append_message(draft)
                .await
                .expect("追加消息")
                .id,
        );
    }
    ids
}

async fn fork_rpc(
    service: &CoreService,
    state: &mut oc_core::ConnectionState,
    id: i64,
    request: SessionForkParams,
) -> oc_protocol::RpcResponse {
    call_rpc(
        service,
        state,
        id,
        methods::SESSION_FORK,
        serde_json::to_value(request).expect("参数"),
    )
    .await
}

async fn fork_ok(
    service: &CoreService,
    state: &mut oc_core::ConnectionState,
    id: i64,
    request: SessionForkParams,
) -> SessionCreateResult {
    let response = fork_rpc(service, state, id, request).await;
    assert!(response.error.is_none(), "分叉失败：{:?}", response.error);
    serde_json::from_value(response.result.expect("结果")).expect("解析")
}

#[tokio::test]
async fn boundary_validation_rejects_unpaired_tools_and_hidden_branches() {
    let root = temp_root("oc-fork-boundaries");
    let (repositories, source_id) = setup_session(&root).await;
    let ids = seed_tool_transcript(&repositories, &source_id).await;
    let service = CoreService::with_provider(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "test",
        Arc::new(MockProvider::new(Vec::new())),
    )
    .expect("CoreService");
    let mut state = initialized_state(&service).await;
    let epoch = claim(&repositories, &source_id, "client-a").await;
    let baseline_sessions = repositories
        .sessions
        .list_sessions()
        .await
        .expect("会话")
        .len();
    for (id, boundary) in [
        (
            1,
            SessionForkBoundary::ThroughMessage {
                message_id: ids[1].clone(),
            },
        ),
        (
            2,
            SessionForkBoundary::BeforeMessage {
                message_id: ids[2].clone(),
            },
        ),
        (
            3,
            SessionForkBoundary::ThroughMessage {
                message_id: "missing".to_owned(),
            },
        ),
    ] {
        let response = fork_rpc(
            &service,
            &mut state,
            id,
            params(&source_id, epoch, boundary),
        )
        .await;
        assert_eq!(
            response.error.expect("非法边界").code,
            JsonRpcErrorCode::INVALID_PARAMS
        );
    }
    assert_eq!(
        repositories
            .sessions
            .list_sessions()
            .await
            .expect("会话")
            .len(),
        baseline_sessions,
        "失败分叉不留下目标会话"
    );
    let through_tool = fork_ok(
        &service,
        &mut state,
        4,
        params(
            &source_id,
            epoch,
            SessionForkBoundary::ThroughMessage {
                message_id: ids[2].clone(),
            },
        ),
    )
    .await;
    assert_eq!(
        repositories
            .messages
            .list_messages(&through_tool.session.id)
            .await
            .expect("消息")
            .len(),
        3
    );
    assert_eq!(
        through_tool.session.forked_from_message_id.as_deref(),
        Some(ids[2].as_str())
    );
    let before_user = fork_ok(
        &service,
        &mut state,
        5,
        params(
            &source_id,
            epoch,
            SessionForkBoundary::BeforeMessage {
                message_id: ids[4].clone(),
            },
        ),
    )
    .await;
    assert_eq!(
        repositories
            .messages
            .list_messages(&before_user.session.id)
            .await
            .expect("消息")
            .len(),
        4
    );
    let through_user = fork_ok(
        &service,
        &mut state,
        6,
        params(
            &source_id,
            epoch,
            SessionForkBoundary::ThroughMessage {
                message_id: ids[4].clone(),
            },
        ),
    )
    .await;
    let copied = repositories
        .messages
        .list_messages(&through_user.session.id)
        .await
        .expect("消息");
    assert_eq!(copied.len(), 5);
    assert_eq!(copied.last().expect("最后").role, MessageRole::User);
    // rewind 到 a1，u2/a2 成为隐藏分支。
    repositories
        .messages
        .set_active_head(&source_id, Some(&ids[3]), 10)
        .await
        .expect("回退");
    let hidden_boundary = fork_rpc(
        &service,
        &mut state,
        7,
        params(
            &source_id,
            epoch,
            SessionForkBoundary::ThroughMessage {
                message_id: ids[4].clone(),
            },
        ),
    )
    .await;
    assert_eq!(
        hidden_boundary.error.expect("隐藏分支不可作为边界").code,
        JsonRpcErrorCode::INVALID_PARAMS
    );
    let active_fork = fork_ok(
        &service,
        &mut state,
        8,
        params(&source_id, epoch, SessionForkBoundary::End),
    )
    .await;
    let active_messages = repositories
        .messages
        .list_messages(&active_fork.session.id)
        .await
        .expect("活动链");
    assert_eq!(active_messages.len(), 4);
    assert_eq!(
        active_fork.session.forked_from_message_id.as_deref(),
        Some(ids[3].as_str())
    );
    // fork-of-fork：从子会话当前活动链继续。
    repositories
        .messages
        .append_message(MessageDraft::text(
            active_fork.session.id.clone(),
            MessageRole::User,
            "继续分支",
        ))
        .await
        .expect("子会话追加");
    let child_epoch = claim(&repositories, &active_fork.session.id, "client-a").await;
    let fork_of_fork = fork_ok(
        &service,
        &mut state,
        9,
        params(
            &active_fork.session.id,
            child_epoch,
            SessionForkBoundary::End,
        ),
    )
    .await;
    assert_eq!(
        fork_of_fork.session.forked_from_session_id.as_deref(),
        Some(active_fork.session.id.as_str())
    );
    assert_eq!(
        repositories
            .messages
            .list_messages(&fork_of_fork.session.id)
            .await
            .expect("消息")
            .len(),
        5
    );
}

#[tokio::test]
async fn new_worktree_fork_creates_isolated_checkout_with_session_binding() {
    let root = temp_root("oc-fork-worktree");
    let repo_path = root.join("repo");
    fs::create_dir_all(&repo_path).expect("仓库目录");
    run_git(&repo_path, &["init"]);
    run_git(&repo_path, &["config", "user.email", "test@example.com"]);
    run_git(&repo_path, &["config", "user.name", "Test"]);
    fs::write(repo_path.join("README.md"), "hello").expect("写文件");
    run_git(&repo_path, &["add", "."]);
    run_git(&repo_path, &["commit", "-m", "init"]);
    let (repositories, _) = setup_session(&root).await;
    let project = repositories
        .projects
        .add_project(repo_path.to_string_lossy().into_owned(), "repo".to_owned())
        .await
        .expect("注册仓库项目");
    let source = repositories
        .sessions
        .create_session(CreateSessionParams {
            project_id: project.id,
            title: "源会话".to_owned(),
            mode: None,
            agent_profile: None,
            cwd: None,
            additional_dirs: Vec::new(),
            worktree: None,
        })
        .await
        .expect("创建源会话");
    let service = CoreService::with_provider(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "test",
        Arc::new(MockProvider::new(Vec::new())),
    )
    .expect("CoreService");
    let mut state = initialized_state(&service).await;
    let epoch = claim(&repositories, &source.id, "client-a").await;
    let mut request = params(&source.id, epoch, SessionForkBoundary::End);
    request.workspace = SessionForkWorkspace::NewWorktree { base_branch: None };
    let forked = fork_ok(&service, &mut state, 1, request).await;
    let worktree = forked.session.worktree.expect("新 worktree 绑定");
    assert_ne!(forked.session.cwd, source.cwd);
    assert!(worktree.branch.starts_with("oc-wt/fork-"));
    assert!(
        std::path::Path::new(&forked.session.cwd)
            .join("README.md")
            .is_file()
    );
    assert!(
        repositories
            .worktrees
            .is_path_referenced(&forked.session.cwd)
            .await
            .expect("引用检查")
    );
    assert_eq!(
        forked.session.project_id, source.project_id,
        "仍属于同一项目"
    );
    run_git(&repo_path, &["worktree", "list"]);
}

fn run_git(cwd: &std::path::Path, args: &[&str]) {
    let output = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .expect("启动 git");
    assert!(
        output.status.success(),
        "git {:?} 失败：{}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
}
