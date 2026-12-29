//! 默认 Worktree 管理器：名称校验、Git 生命周期、任务绑定与脏工作区保护。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use uuid::Uuid;

use crate::domain::repositories::{TaskRepository, WorktreeRepository};
use crate::harness::clock::Clock;
use crate::harness::tasks::{TaskBindOutcome, TaskBindWorktreeRequest, TaskStatus};

use super::error::WorktreeError;
use super::name::validate_worktree_name;
use super::ports::{
    GitWorktreeChangesRequest, GitWorktreeCreate, GitWorktreeMerge, GitWorktreeRemove,
    WorktreeFuture, WorktreeGit, WorktreeManager, WorktreePullRequest, WorktreePullRequestProvider,
};
use super::types::{
    CleanupWorktreesOutcome, CleanupWorktreesRequest, CreateWorktreePrRequest,
    CreateWorktreeRequest, KeepWorktreeRequest, MergeWorktreeOutcome, MergeWorktreeRequest,
    RemoveWorktreeRequest, WorktreePrOutcome, WorktreeRecord, WorktreeSaveOutcome, WorktreeStatus,
};

/// 仓库根下存放 worktree 的状态目录名。
pub const WORKTREE_STATE_DIR: &str = ".opencreative";
/// 状态目录下的 worktree 子目录名。
pub const WORKTREE_SUBDIR: &str = "worktrees";
/// 新建 worktree 分支前缀。
pub const WORKTREE_BRANCH_PREFIX: &str = "oc-wt/";
/// 创建 worktree 时默认基础引用。
pub const DEFAULT_WORKTREE_BASE_REF: &str = "HEAD";

/// 默认 Worktree 管理器：SQLite 注册表 + Git 端口。
pub struct DefaultWorktreeManager {
    worktrees: Arc<dyn WorktreeRepository>,
    tasks: Arc<dyn TaskRepository>,
    git: Arc<dyn WorktreeGit>,
    pr: Arc<dyn WorktreePullRequestProvider>,
    clock: Arc<dyn Clock>,
}

impl DefaultWorktreeManager {
    /// 装配 worktree 管理器。
    pub fn new(
        worktrees: Arc<dyn WorktreeRepository>,
        tasks: Arc<dyn TaskRepository>,
        git: Arc<dyn WorktreeGit>,
        pr: Arc<dyn WorktreePullRequestProvider>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            worktrees,
            tasks,
            git,
            pr,
            clock,
        }
    }

    async fn discover_repo_root(&self, cwd: &Path) -> Result<(PathBuf, String), WorktreeError> {
        let repo_root = self.git.repo_root(cwd).await?;
        let repo_root_text = path_text(&repo_root);
        Ok((repo_root, repo_root_text))
    }

    async fn ensure_task_bindable(
        &self,
        board_session_id: &str,
        task_id: &str,
    ) -> Result<(), WorktreeError> {
        let task = self
            .tasks
            .get(board_session_id, task_id)
            .await?
            .ok_or_else(|| WorktreeError::TaskNotFound(task_id.to_owned()))?;
        if task.status != TaskStatus::Pending {
            return Err(WorktreeError::TaskNotPending(task_id.to_owned()));
        }
        if let Some(existing) = task.worktree {
            return Err(WorktreeError::TaskAlreadyBound {
                task_id: task_id.to_owned(),
                worktree: existing,
            });
        }
        Ok(())
    }

    async fn rollback_created(&self, record: &WorktreeRecord, reason: &str) {
        if let Err(error) = self
            .git
            .remove(GitWorktreeRemove {
                repo_root: PathBuf::from(&record.repo_root),
                path: PathBuf::from(&record.path),
                branch: record.branch.clone(),
                force: true,
            })
            .await
        {
            tracing::warn!(error = %error, name = %record.name, reason, "回滚 worktree 失败");
        }
        let _ = self
            .worktrees
            .update_status(&record.id, WorktreeStatus::Removed)
            .await;
    }

    async fn bind_task(
        &self,
        record: &WorktreeRecord,
        board_session_id: &str,
        task_id: &str,
    ) -> Result<(), WorktreeError> {
        let outcome = self
            .tasks
            .bind_worktree(TaskBindWorktreeRequest {
                board_session_id: board_session_id.to_owned(),
                task_id: task_id.to_owned(),
                worktree_name: record.name.clone(),
            })
            .await?;
        match outcome {
            TaskBindOutcome::Bound(_) => Ok(()),
            TaskBindOutcome::NotFound => {
                self.rollback_created(record, "任务不存在").await;
                Err(WorktreeError::TaskNotFound(task_id.to_owned()))
            }
            TaskBindOutcome::NotPending(_) => {
                self.rollback_created(record, "任务非 pending").await;
                Err(WorktreeError::TaskNotPending(task_id.to_owned()))
            }
            TaskBindOutcome::AlreadyBound(task) => {
                self.rollback_created(record, "任务已绑定其他 worktree")
                    .await;
                Err(WorktreeError::TaskAlreadyBound {
                    task_id: task_id.to_owned(),
                    worktree: task.worktree.unwrap_or_default(),
                })
            }
        }
    }

    async fn ensure_name_available(
        &self,
        repo_root_text: &str,
        name: &str,
    ) -> Result<(), WorktreeError> {
        if let Some(existing) = self.worktrees.get(repo_root_text, name).await?
            && existing.status.is_usable()
        {
            return Err(WorktreeError::AlreadyExists(name.to_owned()));
        }
        Ok(())
    }

    async fn save_created(&self, record: WorktreeRecord) -> Result<WorktreeRecord, WorktreeError> {
        let rollback = record.clone();
        match self.worktrees.save(record).await {
            Ok(WorktreeSaveOutcome::Saved(saved)) => Ok(saved),
            Ok(WorktreeSaveOutcome::Duplicate(existing)) => {
                self.rollback_created(&rollback, "重复注册").await;
                Err(WorktreeError::AlreadyExists(existing.name))
            }
            Err(error) => {
                self.rollback_created(&rollback, "注册失败").await;
                Err(error.into())
            }
        }
    }

    async fn ensure_removable(
        &self,
        record: &WorktreeRecord,
        discard_changes: bool,
    ) -> Result<(), WorktreeError> {
        if let Some(task_id) = &record.task_id
            && let Some(task) = self.tasks.get(&record.board_session_id, task_id).await?
            && task.status == TaskStatus::InProgress
        {
            return Err(WorktreeError::InUse(record.name.clone()));
        }
        if discard_changes {
            return Ok(());
        }
        let changes = self
            .git
            .changes(GitWorktreeChangesRequest {
                path: PathBuf::from(&record.path),
                base_commit: record.base_commit.clone(),
            })
            .await?;
        if changes.files > 0 || changes.commits > 0 {
            return Err(WorktreeError::Dirty {
                name: record.name.clone(),
                files: changes.files,
                commits: changes.commits,
            });
        }
        Ok(())
    }

    async fn apply_removal(
        &self,
        repo_root: PathBuf,
        record: &WorktreeRecord,
    ) -> Result<WorktreeRecord, WorktreeError> {
        self.git
            .remove(GitWorktreeRemove {
                repo_root,
                path: PathBuf::from(&record.path),
                branch: record.branch.clone(),
                force: true,
            })
            .await?;
        let updated = self
            .worktrees
            .update_status(&record.id, WorktreeStatus::Removed)
            .await?
            .ok_or_else(|| WorktreeError::NotFound(record.name.clone()))?;
        if let Some(task_id) = &record.task_id {
            let _ = self
                .tasks
                .clear_worktree_if_pending(&record.board_session_id, task_id, &record.name)
                .await?;
        }
        Ok(updated)
    }
}

impl WorktreeManager for DefaultWorktreeManager {
    fn create(
        &self,
        request: CreateWorktreeRequest,
    ) -> WorktreeFuture<'_, Result<WorktreeRecord, WorktreeError>> {
        Box::pin(async move {
            validate_worktree_name(&request.name)?;
            let (repo_root, repo_root_text) = self.discover_repo_root(&request.cwd).await?;
            if let Some(task_id) = &request.task_id {
                self.ensure_task_bindable(&request.board_session_id, task_id)
                    .await?;
            }
            self.ensure_name_available(&repo_root_text, &request.name)
                .await?;
            let path = repo_root
                .join(WORKTREE_STATE_DIR)
                .join(WORKTREE_SUBDIR)
                .join(&request.name);
            let branch = format!("{WORKTREE_BRANCH_PREFIX}{}", request.name);
            let created = self
                .git
                .create(GitWorktreeCreate {
                    repo_root: repo_root.clone(),
                    path: path.clone(),
                    branch: branch.clone(),
                    base_ref: DEFAULT_WORKTREE_BASE_REF.to_owned(),
                })
                .await?;
            let now = self.clock.now_ms();
            let record = WorktreeRecord {
                id: Uuid::new_v4().to_string(),
                name: request.name.clone(),
                board_session_id: request.board_session_id.clone(),
                repo_root: repo_root_text,
                path: path_text(&path),
                branch,
                base_branch: DEFAULT_WORKTREE_BASE_REF.to_owned(),
                base_commit: created.base_commit,
                task_id: request.task_id.clone(),
                status: WorktreeStatus::Active,
                created_at_ms: now,
                updated_at_ms: now,
            };
            let saved = self.save_created(record).await?;
            if let Some(task_id) = &request.task_id {
                self.bind_task(&saved, &request.board_session_id, task_id)
                    .await?;
            }
            Ok(saved)
        })
    }

    fn remove(
        &self,
        request: RemoveWorktreeRequest,
    ) -> WorktreeFuture<'_, Result<WorktreeRecord, WorktreeError>> {
        Box::pin(async move {
            validate_worktree_name(&request.name)?;
            let (repo_root, repo_root_text) = self.discover_repo_root(&request.cwd).await?;
            let record = self
                .worktrees
                .get(&repo_root_text, &request.name)
                .await?
                .ok_or_else(|| WorktreeError::NotFound(request.name.clone()))?;
            if record.status == WorktreeStatus::Removed {
                return Err(WorktreeError::AlreadyRemoved(request.name));
            }
            self.ensure_removable(&record, request.discard_changes)
                .await?;
            self.apply_removal(repo_root, &record).await
        })
    }

    fn keep(
        &self,
        request: KeepWorktreeRequest,
    ) -> WorktreeFuture<'_, Result<WorktreeRecord, WorktreeError>> {
        Box::pin(async move {
            validate_worktree_name(&request.name)?;
            let (_, repo_root_text) = self.discover_repo_root(&request.cwd).await?;
            let record = self
                .worktrees
                .get(&repo_root_text, &request.name)
                .await?
                .ok_or_else(|| WorktreeError::NotFound(request.name.clone()))?;
            match record.status {
                WorktreeStatus::Kept => Ok(record),
                WorktreeStatus::Removed => Err(WorktreeError::AlreadyRemoved(request.name)),
                WorktreeStatus::Active => self
                    .worktrees
                    .update_status(&record.id, WorktreeStatus::Kept)
                    .await?
                    .ok_or(WorktreeError::NotFound(request.name)),
            }
        })
    }

    fn list(&self, cwd: &Path) -> WorktreeFuture<'_, Result<Vec<WorktreeRecord>, WorktreeError>> {
        let cwd = cwd.to_path_buf();
        Box::pin(async move {
            let (_, repo_root_text) = self.discover_repo_root(&cwd).await?;
            Ok(self.worktrees.list(&repo_root_text).await?)
        })
    }

    fn merge(
        &self,
        request: MergeWorktreeRequest,
    ) -> WorktreeFuture<'_, Result<MergeWorktreeOutcome, WorktreeError>> {
        Box::pin(async move {
            validate_worktree_name(&request.name)?;
            let (repo_root, repo_root_text) = self.discover_repo_root(&request.cwd).await?;
            let record = self
                .worktrees
                .get(&repo_root_text, &request.name)
                .await?
                .ok_or_else(|| WorktreeError::NotFound(request.name.clone()))?;
            if !record.status.is_usable() {
                return Err(WorktreeError::AlreadyRemoved(request.name));
            }
            let outcome = self
                .git
                .merge_into_current(GitWorktreeMerge {
                    repo_root,
                    branch: record.branch.clone(),
                })
                .await?;
            Ok(MergeWorktreeOutcome {
                record,
                merged: outcome.merged,
                commit: outcome.commit,
            })
        })
    }

    fn create_pr(
        &self,
        request: CreateWorktreePrRequest,
    ) -> WorktreeFuture<'_, Result<WorktreePrOutcome, WorktreeError>> {
        Box::pin(async move {
            validate_worktree_name(&request.name)?;
            if request.title.trim().is_empty() {
                return Err(WorktreeError::Git("PR 标题不能为空".to_owned()));
            }
            let (repo_root, repo_root_text) = self.discover_repo_root(&request.cwd).await?;
            let record = self
                .worktrees
                .get(&repo_root_text, &request.name)
                .await?
                .ok_or_else(|| WorktreeError::NotFound(request.name.clone()))?;
            if !record.status.is_usable() {
                return Err(WorktreeError::AlreadyRemoved(request.name));
            }
            let base_branch = request.base_branch.unwrap_or_else(|| "main".to_owned());
            let url = self
                .pr
                .create(WorktreePullRequest {
                    repo_root,
                    branch: record.branch.clone(),
                    base_branch,
                    title: request.title,
                    body: request.body,
                })
                .await?;
            Ok(WorktreePrOutcome { record, url })
        })
    }

    fn cleanup(
        &self,
        request: CleanupWorktreesRequest,
    ) -> WorktreeFuture<'_, Result<CleanupWorktreesOutcome, WorktreeError>> {
        Box::pin(async move {
            let (repo_root, repo_root_text) = self.discover_repo_root(&request.cwd).await?;
            let records = self.worktrees.list(&repo_root_text).await?;
            let mut outcome = CleanupWorktreesOutcome::default();
            for record in records {
                if record.status != WorktreeStatus::Active {
                    if record.status.is_usable() {
                        outcome.skipped.push(record.name);
                    }
                    continue;
                }
                if self.ensure_removable(&record, false).await.is_err() {
                    outcome.skipped.push(record.name);
                    continue;
                }
                match self.apply_removal(repo_root.clone(), &record).await {
                    Ok(_) => outcome.removed.push(record.name),
                    Err(error) => {
                        tracing::warn!(error = %error, name = %record.name, "清理 worktree 失败");
                        outcome.skipped.push(record.name);
                    }
                }
            }
            Ok(outcome)
        })
    }
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}
