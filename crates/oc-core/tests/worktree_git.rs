//! s18 真实 Git worktree 契约测试（需要本机安装 git；默认忽略）。
//!
//! 运行方式：`cargo test -p oc-core --test worktree_git -- --ignored`

mod common;

use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use common::worktree_support::worktree_path;
use common::{setup_session, temp_root};
use oc_core::harness::clock::SystemClock;
use oc_core::harness::tasks::{TaskDraft, TaskStatus};
use oc_core::harness::worktree::{
    CreateWorktreeRequest, DefaultWorktreeManager, GitCliWorktree, GitWorktreeChangesRequest,
    GitWorktreeCreate, GitWorktreeRemove, RemoveWorktreeRequest, WorktreeChanges, WorktreeError,
    WorktreeGit, WorktreeManager, WorktreeStatus,
};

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
    std::fs::create_dir_all(root).expect("创建仓库目录");
    git(root, &["init"]);
    git(root, &["config", "user.email", "test@example.com"]);
    git(root, &["config", "user.name", "Test"]);
    std::fs::write(root.join("tracked.txt"), "initial\n").expect("写入初始文件");
    git(root, &["add", "."]);
    git(root, &["commit", "-m", "init"]);
}

#[tokio::test]
#[ignore = "需要本机安装 git"]
async fn git_cli_creates_worktree_detects_changes_and_removes() {
    let repo = temp_root("oc-wt-git-cli");
    init_repo(&repo);
    let base_head = git(&repo, &["rev-parse", "HEAD"]);
    let nested = repo.join("nested").join("dir");
    std::fs::create_dir_all(&nested).expect("创建子目录");

    let backend = GitCliWorktree::new();
    let discovered = backend.repo_root(&nested).await.expect("发现仓库根");
    assert_eq!(
        std::fs::canonicalize(&discovered).expect("规范化发现路径"),
        std::fs::canonicalize(&repo).expect("规范化仓库路径")
    );

    let path = worktree_path(&repo, "demo");
    let branch = "oc-wt/demo".to_owned();
    let created = backend
        .create(GitWorktreeCreate {
            repo_root: discovered.clone(),
            path: path.clone(),
            branch: branch.clone(),
            base_ref: "HEAD".to_owned(),
        })
        .await
        .expect("创建真实 worktree");
    assert_eq!(created.base_commit, base_head);
    assert_eq!(git(&path, &["rev-parse", "--abbrev-ref", "HEAD"]), branch);
    assert!(path.join("tracked.txt").exists());

    let clean = backend
        .changes(GitWorktreeChangesRequest {
            path: path.clone(),
            base_commit: created.base_commit.clone(),
        })
        .await
        .expect("查询干净状态");
    assert_eq!(
        clean,
        WorktreeChanges {
            files: 0,
            commits: 0
        }
    );

    std::fs::write(path.join("new.txt"), "dirty\n").expect("写入未跟踪文件");
    let dirty = backend
        .changes(GitWorktreeChangesRequest {
            path: path.clone(),
            base_commit: created.base_commit.clone(),
        })
        .await
        .expect("查询脏状态");
    assert!(dirty.files >= 1);
    assert_eq!(dirty.commits, 0);

    std::fs::write(path.join("tracked.txt"), "changed\n").expect("修改已跟踪文件");
    git(&path, &["add", "."]);
    git(&path, &["commit", "-m", "worktree commit"]);
    let committed = backend
        .changes(GitWorktreeChangesRequest {
            path: path.clone(),
            base_commit: created.base_commit.clone(),
        })
        .await
        .expect("查询提交状态");
    assert!(committed.commits >= 1);

    backend
        .remove(GitWorktreeRemove {
            repo_root: discovered,
            path: path.clone(),
            branch: branch.clone(),
            force: true,
        })
        .await
        .expect("移除 worktree");
    assert!(!path.exists());
    let branches = git(&repo, &["branch", "--list", &branch]);
    assert!(branches.is_empty(), "分支应被删除：{branches}");
}

#[tokio::test]
#[ignore = "需要本机安装 git"]
async fn manager_enforces_dirty_guard_with_real_git_and_sqlite() {
    let root = temp_root("oc-wt-git-manager");
    let (repositories, lead_session_id) = setup_session(&root).await;
    let project_dir = root.join("project");
    init_repo(&project_dir);
    let manager = DefaultWorktreeManager::new(
        Arc::clone(&repositories.worktrees),
        Arc::clone(&repositories.tasks),
        Arc::new(GitCliWorktree::new()),
        Arc::new(oc_core::harness::worktree::GhCliPullRequestProvider::new()),
        Arc::new(SystemClock),
    );
    let task = repositories
        .tasks
        .create(
            &lead_session_id,
            TaskDraft {
                subject: "真实 git 任务".to_owned(),
                description: String::new(),
                blocked_by: Vec::new(),
            },
        )
        .await
        .expect("创建任务");
    let record = manager
        .create(CreateWorktreeRequest {
            cwd: project_dir.clone(),
            board_session_id: lead_session_id.clone(),
            name: "real-fix".to_owned(),
            task_id: Some(task.id.clone()),
        })
        .await
        .expect("创建真实 worktree");
    assert_eq!(record.status, WorktreeStatus::Active);
    assert!(!record.base_commit.is_empty());
    std::fs::write(Path::new(&record.path).join("dirty.txt"), "dirty\n").expect("写入脏文件");

    let error = manager
        .remove(RemoveWorktreeRequest {
            cwd: project_dir.clone(),
            name: "real-fix".to_owned(),
            discard_changes: false,
        })
        .await
        .expect_err("脏工作区必须拒绝");
    assert!(matches!(error, WorktreeError::Dirty { .. }));

    let removed = manager
        .remove(RemoveWorktreeRequest {
            cwd: project_dir,
            name: "real-fix".to_owned(),
            discard_changes: true,
        })
        .await
        .expect("强制删除");
    assert_eq!(removed.status, WorktreeStatus::Removed);
    assert!(!Path::new(&removed.path).exists());
    let bound = repositories
        .tasks
        .get(&lead_session_id, &task.id)
        .await
        .expect("读取任务")
        .expect("任务存在");
    assert_eq!(bound.status, TaskStatus::Pending);
    assert!(bound.worktree.is_none());
}
