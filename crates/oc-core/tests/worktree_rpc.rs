//! `worktree.list` RPC 契约测试：会话校验、非 Git 错误与仓库记录映射。

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::CoreService;
use oc_core::harness::worktree::{WorktreeRecord, WorktreeSaveOutcome, WorktreeStatus};
use oc_protocol::{
    JsonRpcErrorCode, RequestId, RpcRequest, RpcResponse, WorktreeListResult, methods,
};
use serde_json::json;

async fn call(
    service: &CoreService,
    state: &mut oc_core::ConnectionState,
    id: i64,
    params: serde_json::Value,
) -> RpcResponse {
    service
        .handle(
            state,
            RpcRequest::from_params(RequestId::Integer(id), methods::WORKTREE_LIST, &params)
                .expect("构造请求"),
        )
        .await
}

fn ok<T: serde::de::DeserializeOwned>(response: RpcResponse) -> T {
    assert!(response.error.is_none(), "RPC 应成功：{:?}", response.error);
    serde_json::from_value(response.result.expect("结果")).expect("解析结果")
}

fn git(cwd: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(cwd)
        .args(args)
        .output()
        .expect("启动 git");
    assert!(
        output.status.success(),
        "git {args:?} 失败：{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn init_repo(root: &Path) {
    fs::create_dir_all(root).expect("创建仓库目录");
    git(root, &["init"]);
    git(root, &["config", "user.email", "test@example.com"]);
    git(root, &["config", "user.name", "Test"]);
    fs::write(root.join("README.md"), "init\n").expect("写入初始文件");
    git(root, &["add", "."]);
    git(root, &["commit", "-m", "init"]);
}

#[tokio::test]
async fn worktree_list_rejects_missing_session_and_non_git_workspace() {
    let root = temp_root("oc-worktree-rpc");
    let (repositories, session_id) = setup_session(&root).await;
    let service = CoreService::new(repositories, TEST_AUTH_TOKEN, "test").expect("服务");
    let mut state = initialized_state(&service).await;

    let missing = call(
        &service,
        &mut state,
        1,
        json!({ "session_id": "missing-session" }),
    )
    .await;
    assert_eq!(
        missing.error.as_ref().map(|error| error.code),
        Some(JsonRpcErrorCode::NOT_FOUND)
    );

    let non_git = call(&service, &mut state, 2, json!({ "session_id": session_id })).await;
    assert_eq!(
        non_git.error.as_ref().map(|error| error.code),
        Some(JsonRpcErrorCode::INVALID_PARAMS)
    );
    assert!(
        non_git
            .error
            .as_ref()
            .is_some_and(|error| error.message.contains("Git 仓库"))
    );
}

#[tokio::test]
#[ignore = "需要本机安装 git"]
async fn worktree_list_returns_repository_records() {
    let root = temp_root("oc-worktree-rpc-git");
    let (repositories, session_id) = setup_session(&root).await;
    let project = root.join("project");
    init_repo(&project);
    let repo_root = git(&project, &["rev-parse", "--show-toplevel"]);
    let worktree_dir = project.join(".opencreative").join("worktrees").join("docs");
    let saved = repositories
        .worktrees
        .save(WorktreeRecord {
            id: "wt-docs".to_owned(),
            name: "docs".to_owned(),
            board_session_id: session_id.clone(),
            repo_root,
            path: worktree_dir.to_string_lossy().into_owned(),
            branch: "oc-wt/docs".to_owned(),
            base_branch: "HEAD".to_owned(),
            base_commit: "fake-base-sha".to_owned(),
            task_id: None,
            status: WorktreeStatus::Active,
            created_at_ms: 100,
            updated_at_ms: 100,
        })
        .await
        .expect("保存 worktree 记录");
    assert!(matches!(saved, WorktreeSaveOutcome::Saved(_)));
    let service = CoreService::new(repositories, TEST_AUTH_TOKEN, "test").expect("服务");
    let mut state = initialized_state(&service).await;

    let result: WorktreeListResult =
        ok(call(&service, &mut state, 1, json!({ "session_id": session_id })).await);
    assert_eq!(result.worktrees.len(), 1);
    let record = &result.worktrees[0];
    assert_eq!(record.name, "docs");
    assert_eq!(record.branch, "oc-wt/docs");
    assert_eq!(record.status, "active");
    assert_eq!(record.path, worktree_dir.to_string_lossy());
}
