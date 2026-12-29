//! Worktree 测试夹具：FakeWorktreeGit、真实 SQLite 场景与任务/worktree 预置辅助。

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use oc_core::Repositories;
use oc_core::harness::clock::{Clock, ManualClock};
use oc_core::harness::tasks::{
    TaskBindOutcome, TaskBindWorktreeRequest, TaskDraft, TaskItem, TaskStatus,
};
use oc_core::harness::worktree::{
    CreateWorktreeRequest, DefaultWorktreeManager, GhCliPullRequestProvider,
    GitWorktreeChangesRequest, GitWorktreeCreate, GitWorktreeCreated, GitWorktreeMerge,
    GitWorktreeMergeOutcome, GitWorktreeRemove, WorktreeChanges, WorktreeError, WorktreeFuture,
    WorktreeGit, WorktreeManager, WorktreeRecord, WorktreeSaveOutcome, WorktreeStatus,
};

use super::team_support::NOW_MS;
use super::{setup_session, temp_root};

struct FakeState {
    repo_root: Option<PathBuf>,
    changes: WorktreeChanges,
    base_commit: String,
    created: Vec<GitWorktreeCreate>,
    removed: Vec<GitWorktreeRemove>,
}

/// 内存 WorktreeGit 替身：真实创建/删除临时目录以支持 is_dir 校验。
#[derive(Clone)]
pub struct FakeWorktreeGit {
    state: Arc<Mutex<FakeState>>,
}

impl FakeWorktreeGit {
    /// 以指定仓库根创建替身。
    pub fn new(repo_root: Option<PathBuf>) -> Self {
        Self {
            state: Arc::new(Mutex::new(FakeState {
                repo_root,
                changes: WorktreeChanges {
                    files: 0,
                    commits: 0,
                },
                base_commit: "fake-base-sha".to_owned(),
                created: Vec::new(),
                removed: Vec::new(),
            })),
        }
    }

    /// 修改仓库根解析结果（`None` 模拟非 Git 仓库）。
    pub fn set_repo_root(&self, repo_root: Option<PathBuf>) {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .repo_root = repo_root;
    }

    /// 设置 dirty 文件数与领先提交数。
    pub fn set_changes(&self, files: u32, commits: u32) {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .changes = WorktreeChanges { files, commits };
    }

    /// 已创建 worktree 请求快照。
    pub fn created_requests(&self) -> Vec<GitWorktreeCreate> {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .created
            .clone()
    }

    /// 已移除 worktree 请求快照。
    pub fn removed_requests(&self) -> Vec<GitWorktreeRemove> {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .removed
            .clone()
    }
}

impl WorktreeGit for FakeWorktreeGit {
    fn repo_root(&self, cwd: &Path) -> WorktreeFuture<'_, Result<PathBuf, WorktreeError>> {
        let cwd = cwd.to_path_buf();
        let root = self
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .repo_root
            .clone();
        Box::pin(async move {
            root.ok_or_else(|| WorktreeError::NotGitRepository(cwd.display().to_string()))
        })
    }

    fn create(
        &self,
        request: GitWorktreeCreate,
    ) -> WorktreeFuture<'_, Result<GitWorktreeCreated, WorktreeError>> {
        Box::pin(async move {
            std::fs::create_dir_all(&request.path)
                .map_err(|error| WorktreeError::Git(format!("创建目录失败：{error}")))?;
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            let base_commit = state.base_commit.clone();
            state.created.push(request);
            Ok(GitWorktreeCreated { base_commit })
        })
    }

    fn remove(&self, request: GitWorktreeRemove) -> WorktreeFuture<'_, Result<(), WorktreeError>> {
        Box::pin(async move {
            if request.path.exists() {
                let _ = std::fs::remove_dir_all(&request.path);
            }
            self.state
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .removed
                .push(request);
            Ok(())
        })
    }

    fn changes(
        &self,
        _request: GitWorktreeChangesRequest,
    ) -> WorktreeFuture<'_, Result<WorktreeChanges, WorktreeError>> {
        let changes = self
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .changes;
        Box::pin(async move { Ok(changes) })
    }

    fn merge_into_current(
        &self,
        request: GitWorktreeMerge,
    ) -> WorktreeFuture<'_, Result<GitWorktreeMergeOutcome, WorktreeError>> {
        Box::pin(async move {
            Ok(GitWorktreeMergeOutcome {
                merged: true,
                commit: Some(format!("merged:{}", request.branch)),
            })
        })
    }
}

/// 绑定真实 SQLite、FakeWorktreeGit 与 DefaultWorktreeManager 的场景。
pub struct WorktreeCase {
    pub root: PathBuf,
    pub project_dir: PathBuf,
    pub repositories: Repositories,
    pub lead_session_id: String,
    pub git: FakeWorktreeGit,
    pub manager: Arc<dyn WorktreeManager>,
    pub clock: Arc<dyn Clock>,
}

/// 创建 worktree 测试场景（project_dir 作为伪 Git 仓库根）。
pub async fn setup_worktree_case(prefix: &str) -> WorktreeCase {
    let root = temp_root(prefix);
    let (repositories, lead_session_id) = setup_session(&root).await;
    let project_dir = root.join("project");
    let git = FakeWorktreeGit::new(Some(project_dir.clone()));
    let clock: Arc<dyn Clock> = Arc::new(ManualClock::new(NOW_MS));
    let git_port: Arc<dyn WorktreeGit> = Arc::new(git.clone());
    let manager: Arc<dyn WorktreeManager> = Arc::new(DefaultWorktreeManager::new(
        Arc::clone(&repositories.worktrees),
        Arc::clone(&repositories.tasks),
        git_port,
        Arc::new(GhCliPullRequestProvider::new()),
        Arc::clone(&clock),
    ));
    WorktreeCase {
        root,
        project_dir,
        repositories,
        lead_session_id,
        git,
        manager,
        clock,
    }
}

/// 在 lead 会话任务板创建任务。
pub async fn create_task(case: &WorktreeCase, subject: &str) -> TaskItem {
    case.repositories
        .tasks
        .create(
            &case.lead_session_id,
            TaskDraft {
                subject: subject.to_owned(),
                description: format!("desc:{subject}"),
                blocked_by: Vec::new(),
            },
        )
        .await
        .expect("创建任务")
}

/// 创建 worktree（可选绑定任务）。
pub async fn create_worktree(
    case: &WorktreeCase,
    name: &str,
    task_id: Option<String>,
) -> WorktreeRecord {
    case.manager
        .create(CreateWorktreeRequest {
            cwd: case.project_dir.clone(),
            board_session_id: case.lead_session_id.clone(),
            name: name.to_owned(),
            task_id,
        })
        .await
        .expect("创建 worktree")
}

/// 计算 worktree 默认路径。
pub fn worktree_path(project_dir: &Path, name: &str) -> PathBuf {
    project_dir
        .join(".opencreative")
        .join("worktrees")
        .join(name)
}

/// 预置一个已绑定任务的 Worktree 记录（不执行 Git，用于 AgentLoop cwd 运行时测试）。
pub async fn seed_bound_worktree(
    repositories: &Repositories,
    board_session_id: &str,
    task_id: &str,
    worktree_name: &str,
    repo_root: &Path,
    path: &Path,
    now_ms: u64,
) -> TaskItem {
    let record = WorktreeRecord {
        id: format!("wt-{worktree_name}"),
        name: worktree_name.to_owned(),
        board_session_id: board_session_id.to_owned(),
        repo_root: repo_root.to_string_lossy().into_owned(),
        path: path.to_string_lossy().into_owned(),
        branch: format!("oc-wt/{worktree_name}"),
        base_branch: "HEAD".to_owned(),
        base_commit: "fake-base-sha".to_owned(),
        task_id: Some(task_id.to_owned()),
        status: WorktreeStatus::Active,
        created_at_ms: now_ms,
        updated_at_ms: now_ms,
    };
    let saved = repositories
        .worktrees
        .save(record)
        .await
        .expect("保存 worktree 记录");
    assert!(matches!(saved, WorktreeSaveOutcome::Saved(_)));
    let bound = repositories
        .tasks
        .bind_worktree(TaskBindWorktreeRequest {
            board_session_id: board_session_id.to_owned(),
            task_id: task_id.to_owned(),
            worktree_name: worktree_name.to_owned(),
        })
        .await
        .expect("绑定任务");
    match bound {
        TaskBindOutcome::Bound(task) => task,
        other => panic!("任务绑定失败：{other:?}"),
    }
}

/// 读取任务当前快照。
pub async fn task_snapshot(
    repositories: &Repositories,
    board_session_id: &str,
    task_id: &str,
) -> TaskItem {
    repositories
        .tasks
        .get(board_session_id, task_id)
        .await
        .expect("读取任务")
        .expect("任务存在")
}

/// 供测试断言：任务状态字符串。
pub fn status_is(task: &TaskItem, expected: TaskStatus) -> bool {
    task.status == expected
}
