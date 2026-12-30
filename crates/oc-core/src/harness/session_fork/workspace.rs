//! 新 worktree 工作区准备器：基于 WorktreeGit 端口创建隔离检出与补偿清理。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use uuid::Uuid;

use crate::harness::worktree::{
    GitWorktreeCreate, GitWorktreeRemove, WORKTREE_BRANCH_PREFIX, WORKTREE_STATE_DIR,
    WORKTREE_SUBDIR, WorktreeFuture, WorktreeGit,
};

use super::error::ForkError;
use super::ports::{ForkFuture, ForkWorkspaceProvisioner};
use super::types::{ForkWorkspacePlan, ProvisionedWorkspace};

const FORK_WORKTREE_NAME_PREFIX: &str = "fork-";
const MAX_BRANCH_NAME_CHARS: usize = 200;
const PROVISION_TIMEOUT_MS: u64 = 60_000;
const WORKTREE_SUFFIX_LEN: usize = 8;
const FORBIDDEN_BRANCH_PATTERNS: [&str; 8] = ["..", "~", "^", ":", "?", "*", "[", "\\"];

/// 默认 Fork 工作区准备器。
pub struct GitForkWorkspaceProvisioner {
    git: Arc<dyn WorktreeGit>,
}

impl GitForkWorkspaceProvisioner {
    /// 使用 Git 端口创建准备器。
    pub fn new(git: Arc<dyn WorktreeGit>) -> Self {
        Self { git }
    }
}

impl ForkWorkspaceProvisioner for GitForkWorkspaceProvisioner {
    fn provision(
        &self,
        plan: &ForkWorkspacePlan,
    ) -> ForkFuture<'_, Result<ProvisionedWorkspace, ForkError>> {
        let git = Arc::clone(&self.git);
        let plan = plan.clone();
        Box::pin(async move {
            let repo_root = timeout_future(git.repo_root(&plan.source_cwd))
                .await
                .map_err(|error| {
                    ForkError::WorkspaceProvisionFailed(format!("源目录不是 Git 仓库：{error}"))
                })?;
            let base_branch = resolve_base_branch(&git, &plan, &repo_root).await?;
            let suffix = Uuid::new_v4().simple().to_string();
            let name = format!(
                "{FORK_WORKTREE_NAME_PREFIX}{}",
                suffix.chars().take(WORKTREE_SUFFIX_LEN).collect::<String>()
            );
            let branch = format!("{WORKTREE_BRANCH_PREFIX}{name}");
            let path = repo_root
                .join(WORKTREE_STATE_DIR)
                .join(WORKTREE_SUBDIR)
                .join(&name);
            create_worktree(&git, repo_root, path, branch, base_branch).await
        })
    }

    fn compensate(
        &self,
        provisioned: &ProvisionedWorkspace,
    ) -> ForkFuture<'_, Result<(), ForkError>> {
        let git = Arc::clone(&self.git);
        let provisioned = provisioned.clone();
        Box::pin(async move {
            timeout_future(git.remove(GitWorktreeRemove {
                repo_root: provisioned.repo_root,
                path: provisioned.path,
                branch: provisioned.branch,
                force: true,
            }))
            .await
        })
    }
}

async fn resolve_base_branch(
    git: &Arc<dyn WorktreeGit>,
    plan: &ForkWorkspacePlan,
    repo_root: &Path,
) -> Result<String, ForkError> {
    if let Some(branch) = &plan.base_branch {
        return validate_branch(branch);
    }
    if let Some(worktree) = &plan.source_worktree {
        return Ok(worktree.branch.clone());
    }
    timeout_future(git.default_branch(repo_root))
        .await
        .map_err(|error| ForkError::WorkspaceProvisionFailed(format!("无法解析默认分支：{error}")))
}

async fn create_worktree(
    git: &Arc<dyn WorktreeGit>,
    repo_root: PathBuf,
    path: PathBuf,
    branch: String,
    base_branch: String,
) -> Result<ProvisionedWorkspace, ForkError> {
    let created = timeout_future(git.create(GitWorktreeCreate {
        repo_root: repo_root.clone(),
        path: path.clone(),
        branch: branch.clone(),
        base_ref: base_branch.clone(),
    }))
    .await;
    match created {
        Ok(_) => Ok(ProvisionedWorkspace {
            path,
            branch,
            base_branch,
            repo_root,
        }),
        Err(error) => {
            let _ = timeout_future(git.remove(GitWorktreeRemove {
                repo_root,
                path,
                branch,
                force: true,
            }))
            .await;
            Err(ForkError::WorkspaceProvisionFailed(error.to_string()))
        }
    }
}

fn validate_branch(branch: &str) -> Result<String, ForkError> {
    let trimmed = branch.trim();
    let invalid = trimmed.is_empty()
        || trimmed != branch
        || trimmed.chars().count() > MAX_BRANCH_NAME_CHARS
        || trimmed.chars().any(char::is_control)
        || trimmed.chars().any(char::is_whitespace)
        || FORBIDDEN_BRANCH_PATTERNS
            .iter()
            .any(|pattern| trimmed.contains(pattern));
    if invalid {
        return Err(ForkError::InvalidOverride(format!(
            "非法基础分支名：{branch}"
        )));
    }
    Ok(trimmed.to_owned())
}

async fn timeout_future<T>(
    future: WorktreeFuture<'_, Result<T, crate::harness::worktree::WorktreeError>>,
) -> Result<T, ForkError> {
    tokio::time::timeout(Duration::from_millis(PROVISION_TIMEOUT_MS), future)
        .await
        .map_err(|_| ForkError::WorkspaceProvisionFailed("worktree 操作超时".to_owned()))?
        .map_err(|error| ForkError::WorkspaceProvisionFailed(error.to_string()))
}
