//! Worktree 清理与 Pull Request 生命周期方法。

use std::path::PathBuf;

use super::error::WorktreeError;
use super::manager::DefaultWorktreeManager;
use super::name::validate_worktree_name;
use super::ports::WorktreePullRequest;
use super::types::{
    CleanupWorktreesOutcome, CleanupWorktreesRequest, CreateWorktreePrRequest, WorktreePrOutcome,
    WorktreeStatus,
};

const DEFAULT_PR_BASE_BRANCH: &str = "main";

impl DefaultWorktreeManager {
    pub(super) async fn create_pr_impl(
        &self,
        request: CreateWorktreePrRequest,
    ) -> Result<WorktreePrOutcome, WorktreeError> {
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
        let base_branch = request
            .base_branch
            .unwrap_or_else(|| DEFAULT_PR_BASE_BRANCH.to_owned());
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
    }

    pub(super) async fn cleanup_impl(
        &self,
        request: CleanupWorktreesRequest,
    ) -> Result<CleanupWorktreesOutcome, WorktreeError> {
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
            match self.apply_removal(PathBuf::from(&repo_root), &record).await {
                Ok(_) => outcome.removed.push(record.name),
                Err(error) => {
                    tracing::warn!(error = %error, name = %record.name, "清理 worktree 失败");
                    outcome.skipped.push(record.name);
                }
            }
        }
        Ok(outcome)
    }
}
