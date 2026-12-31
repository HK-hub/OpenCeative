//! 子代理 worktree 隔离：创建、续聊复用、失败回滚与完成结算。

use std::path::Path;
use std::sync::Arc;

use uuid::Uuid;

use crate::harness::worktree::{
    CreateWorktreeRequest, KeepWorktreeRequest, RemoveWorktreeRequest, WorktreeError,
    WorktreeManager, WorktreeRecord,
};

use super::super::types::{SubagentError, SubagentIsolation, SubagentWorktree};
use super::DefaultSubagentManager;

const SUBAGENT_WORKTREE_PREFIX: &str = "subagent-";
const WORKTREE_DISABLED_REASON: &str = "worktree.enabled=false，worktree 隔离已禁用";
const WORKTREE_MANAGER_MISSING_REASON: &str = "worktree 管理器未装配";

impl DefaultSubagentManager {
    pub(super) async fn create_isolation(
        &self,
        parent: &oc_protocol::Session,
        isolation: SubagentIsolation,
    ) -> Result<Option<WorktreeRecord>, SubagentError> {
        if !isolation.is_worktree() {
            return Ok(None);
        }
        let manager = self.worktree_manager()?;
        let name = format!("{SUBAGENT_WORKTREE_PREFIX}{}", Uuid::new_v4().simple());
        let record = manager
            .create(CreateWorktreeRequest {
                cwd: parent.cwd.clone().into(),
                board_session_id: parent.id.clone(),
                name,
                task_id: None,
            })
            .await
            .map_err(isolation_error)?;
        Ok(Some(record))
    }

    pub(super) async fn resume_isolation(
        &self,
        parent: &oc_protocol::Session,
        isolation: SubagentIsolation,
        previous_name: Option<&str>,
    ) -> Result<Option<WorktreeRecord>, SubagentError> {
        if !isolation.is_worktree() {
            return Ok(None);
        }
        let manager = self.worktree_manager()?;
        if let Some(name) = previous_name
            && let Ok(records) = manager.list(Path::new(&parent.cwd)).await
            && let Some(record) = records.into_iter().find(|record| {
                record.name == name && record.status.is_usable() && Path::new(&record.path).is_dir()
            })
        {
            return Ok(Some(record));
        }
        self.create_isolation(parent, isolation).await
    }

    pub(super) async fn rollback_isolation(
        &self,
        parent: &oc_protocol::Session,
        record: Option<&WorktreeRecord>,
    ) {
        let Some(record) = record else {
            return;
        };
        let Some(manager) = self.runtime.worktrees.as_ref() else {
            return;
        };
        if let Err(error) = manager
            .remove(RemoveWorktreeRequest {
                cwd: parent.cwd.clone().into(),
                name: record.name.clone(),
                discard_changes: true,
            })
            .await
        {
            tracing::warn!(error = %error, name = %record.name, "回滚子代理 worktree 失败");
        }
    }

    pub(super) async fn settle_isolation(
        &self,
        parent: &oc_protocol::Session,
        record: Option<&WorktreeRecord>,
    ) -> Option<SubagentWorktree> {
        let record = record?;
        let Some(manager) = self.runtime.worktrees.as_ref() else {
            return Some(worktree_result(record, true, 0, 0));
        };
        match manager
            .remove(RemoveWorktreeRequest {
                cwd: parent.cwd.clone().into(),
                name: record.name.clone(),
                discard_changes: false,
            })
            .await
        {
            Ok(_) => Some(worktree_result(record, false, 0, 0)),
            Err(WorktreeError::Dirty { files, commits, .. }) => {
                self.keep_isolation(manager.as_ref(), parent, record).await;
                Some(worktree_result(record, true, files, commits))
            }
            Err(error) => {
                tracing::warn!(
                    error = %error,
                    name = %record.name,
                    "结算子代理 worktree 失败，保留 worktree"
                );
                self.keep_isolation(manager.as_ref(), parent, record).await;
                Some(worktree_result(record, true, 0, 0))
            }
        }
    }

    fn worktree_manager(&self) -> Result<&Arc<dyn WorktreeManager>, SubagentError> {
        if !self.settings.snapshot().worktree.enabled {
            return Err(SubagentError::IsolationUnavailable(
                WORKTREE_DISABLED_REASON.to_owned(),
            ));
        }
        self.runtime.worktrees.as_ref().ok_or_else(|| {
            SubagentError::IsolationUnavailable(WORKTREE_MANAGER_MISSING_REASON.to_owned())
        })
    }

    async fn keep_isolation(
        &self,
        manager: &dyn WorktreeManager,
        parent: &oc_protocol::Session,
        record: &WorktreeRecord,
    ) {
        if let Err(error) = manager
            .keep(KeepWorktreeRequest {
                cwd: parent.cwd.clone().into(),
                name: record.name.clone(),
            })
            .await
        {
            tracing::warn!(error = %error, name = %record.name, "标记子代理 worktree 保留失败");
        }
    }
}

fn worktree_result(
    record: &WorktreeRecord,
    retained: bool,
    dirty_files: u32,
    dirty_commits: u32,
) -> SubagentWorktree {
    SubagentWorktree {
        name: record.name.clone(),
        path: record.path.clone(),
        branch: record.branch.clone(),
        retained,
        dirty_files,
        dirty_commits,
    }
}

fn isolation_error(error: WorktreeError) -> SubagentError {
    SubagentError::IsolationUnavailable(error.to_string())
}
