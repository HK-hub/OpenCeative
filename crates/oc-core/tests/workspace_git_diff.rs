//! `workspace.git_diff` 契约测试：参数校验、非 Git 目录与真实仓库差异。

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::CoreService;
use oc_protocol::{
    JsonRpcErrorCode, RequestId, RpcRequest, RpcResponse, WorkspaceGitDiffParams,
    WorkspaceGitDiffResult, methods,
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
    fs::write(root.join("tracked.txt"), "initial\n").expect("写入初始文件");
    git(root, &["add", "."]);
    git(root, &["commit", "-m", "init"]);
}

fn normalized_path(raw: &str) -> String {
    let without_verbatim = raw.strip_prefix(r"\\?\").unwrap_or(raw);
    without_verbatim.replace('\\', "/")
}

#[tokio::test]
async fn workspace_git_diff_rejects_escape_paths_and_missing_sessions() {
    let root = temp_root("oc-git-diff-validate");
    let (repositories, session_id) = setup_session(&root).await;
    let service = CoreService::new(repositories, TEST_AUTH_TOKEN, "test").expect("服务");
    let mut state = initialized_state(&service).await;

    let escaped = call(
        &service,
        &mut state,
        1,
        methods::WORKSPACE_GIT_DIFF,
        json!({ "session_id": session_id, "path": "../outside.txt" }),
    )
    .await;
    assert_eq!(
        escaped.error.as_ref().map(|error| error.code),
        Some(JsonRpcErrorCode::INVALID_PARAMS)
    );

    let absolute = call(
        &service,
        &mut state,
        2,
        methods::WORKSPACE_GIT_DIFF,
        json!({ "session_id": session_id, "path": "/etc/passwd" }),
    )
    .await;
    assert_eq!(
        absolute.error.as_ref().map(|error| error.code),
        Some(JsonRpcErrorCode::INVALID_PARAMS)
    );

    let missing = call(
        &service,
        &mut state,
        3,
        methods::WORKSPACE_GIT_DIFF,
        json!({ "session_id": "missing-session" }),
    )
    .await;
    assert_eq!(
        missing.error.as_ref().map(|error| error.code),
        Some(JsonRpcErrorCode::NOT_FOUND)
    );
}

#[tokio::test]
async fn workspace_git_diff_reports_non_git_workspace() {
    let root = temp_root("oc-git-diff-nonrepo");
    let (repositories, session_id) = setup_session(&root).await;
    let service = CoreService::new(repositories, TEST_AUTH_TOKEN, "test").expect("服务");
    let mut state = initialized_state(&service).await;
    let response = call(
        &service,
        &mut state,
        1,
        methods::WORKSPACE_GIT_DIFF,
        serde_json::to_value(WorkspaceGitDiffParams {
            session_id,
            path: None,
        })
        .expect("参数"),
    )
    .await;
    assert_eq!(
        response.error.as_ref().map(|error| error.code),
        Some(JsonRpcErrorCode::INVALID_PARAMS)
    );
    assert!(
        response
            .error
            .as_ref()
            .is_some_and(|error| error.message.contains("Git 仓库"))
    );
}

#[tokio::test]
#[ignore = "需要本机安装 git"]
async fn workspace_git_diff_returns_tracked_diff_untracked_and_path_filter() {
    let root = temp_root("oc-git-diff-repo");
    let (repositories, session_id) = setup_session(&root).await;
    let project = root.join("project");
    init_repo(&project);
    fs::write(project.join("tracked.txt"), "initial\nchanged\n").expect("修改已跟踪文件");
    fs::write(project.join("staged.txt"), "staged\n").expect("新增已暂存文件");
    git(&project, &["add", "staged.txt"]);
    fs::write(project.join("new.txt"), "untracked\n").expect("新增未跟踪文件");
    let service = CoreService::new(repositories, TEST_AUTH_TOKEN, "test").expect("服务");
    let mut state = initialized_state(&service).await;

    let result: WorkspaceGitDiffResult = ok(call(
        &service,
        &mut state,
        1,
        methods::WORKSPACE_GIT_DIFF,
        serde_json::to_value(WorkspaceGitDiffParams {
            session_id: session_id.clone(),
            path: None,
        })
        .expect("参数"),
    )
    .await);
    let main = result.repositories.first().expect("主仓库差异");
    assert!(main.staged.contains("diff --git a/staged.txt b/staged.txt"));
    assert!(main.staged.contains("+staged"));
    assert!(
        main.unstaged
            .contains("diff --git a/tracked.txt b/tracked.txt")
    );
    assert!(main.unstaged.contains("+changed"));
    assert_eq!(main.untracked, vec!["new.txt".to_owned()]);
    assert!(!main.truncated);
    assert!(!main.root.is_empty());

    let filtered: WorkspaceGitDiffResult = ok(call(
        &service,
        &mut state,
        2,
        methods::WORKSPACE_GIT_DIFF,
        json!({ "session_id": session_id, "path": "tracked.txt" }),
    )
    .await);
    let main = filtered.repositories.first().expect("过滤后的仓库");
    assert!(main.staged.is_empty());
    assert!(main.unstaged.contains("tracked.txt"));
    assert!(main.untracked.is_empty());
}

#[tokio::test]
#[ignore = "需要本机安装 git"]
async fn workspace_git_diff_collects_additional_repositories_and_skips_non_git_dirs() {
    let root = temp_root("oc-git-diff-multi");
    let (repositories, baseline_id) = setup_session(&root).await;
    let baseline = repositories
        .sessions
        .get_session(&baseline_id)
        .await
        .expect("读取会话")
        .expect("会话存在");
    let project_id = baseline.project_id;
    let main_repo = root.join("project");
    init_repo(&main_repo);
    let extra_repo = root.join("extra-repo");
    init_repo(&extra_repo);
    fs::write(extra_repo.join("tracked.txt"), "initial\nextra change\n").expect("修改副仓库");
    let not_git = root.join("docs");
    fs::create_dir_all(&not_git).expect("创建非 Git 目录");
    let extra_text = fs::canonicalize(&extra_repo)
        .expect("规范化副仓库")
        .to_string_lossy()
        .into_owned();
    let not_git_text = fs::canonicalize(&not_git)
        .expect("规范化非 Git 目录")
        .to_string_lossy()
        .into_owned();
    let service = CoreService::new(repositories, TEST_AUTH_TOKEN, "test").expect("服务");
    let mut state = initialized_state(&service).await;
    let created: oc_protocol::SessionCreateResult = ok(call(
        &service,
        &mut state,
        1,
        methods::SESSION_CREATE,
        json!({
            "project_id": project_id,
            "title": "多仓库 Diff",
            "additional_dirs": [extra_text.clone(), not_git_text.clone()]
        }),
    )
    .await);
    let result: WorkspaceGitDiffResult = ok(call(
        &service,
        &mut state,
        2,
        methods::WORKSPACE_GIT_DIFF,
        json!({ "session_id": created.session.id }),
    )
    .await);
    assert_eq!(result.repositories.len(), 2);
    let main_root = fs::canonicalize(&main_repo)
        .expect("规范化主仓库")
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        normalized_path(&result.repositories[0].root),
        normalized_path(&main_root)
    );
    assert_eq!(
        normalized_path(&result.repositories[1].root),
        normalized_path(&extra_text)
    );
    assert!(result.repositories[1].unstaged.contains("extra change"));
    assert_eq!(result.skipped.len(), 1);
    assert_eq!(
        normalized_path(&result.skipped[0].path),
        normalized_path(&not_git_text)
    );
    assert_eq!(result.skipped[0].reason, "not_git_repository");
}
