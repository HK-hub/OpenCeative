//! 默认检查点管理器：编排捕获、预览、恢复、删除与启动恢复。

mod capture;
mod delete;
mod noop;
mod preview;
mod restore;
mod restore_commit;
mod restore_workspace;

use std::sync::Arc;

use oc_protocol::Session;

use crate::domain::repositories::{CheckpointRecord, Repositories};
use crate::harness::clock::{Clock, IdGenerator};
use crate::harness::driver::{SessionExclusiveGuard, TurnRegistry};
use crate::harness::session_scope::SessionSettingsResolver;
use crate::harness::settings::{HarnessSettings, SettingsProvider};

use super::error::CheckpointError;
use super::ports::{CheckpointFuture, CheckpointManager, WorkspaceSnapshotBackend};
use super::types::{CheckpointRestoreOutcome, RestoreCheckpointRequest, TurnCheckpointContext};

pub use noop::NoopCheckpointManager;

/// 默认检查点管理器。
pub struct DefaultCheckpointManager {
    pub(super) repositories: Repositories,
    pub(super) clock: Arc<dyn Clock>,
    pub(super) ids: Arc<dyn IdGenerator>,
    pub(super) backend: Arc<dyn WorkspaceSnapshotBackend>,
    pub(super) settings: Arc<dyn SettingsProvider>,
    pub(super) scope_resolver: Arc<dyn SessionSettingsResolver>,
    pub(super) turns: Arc<TurnRegistry>,
}

/// 默认检查点管理器的装配依赖。
pub struct CheckpointManagerDeps {
    /// 仓储集合。
    pub repositories: Repositories,
    /// 时钟。
    pub clock: Arc<dyn Clock>,
    /// ID 生成器。
    pub ids: Arc<dyn IdGenerator>,
    /// 工作区快照后端。
    pub backend: Arc<dyn WorkspaceSnapshotBackend>,
    /// 设置提供者。
    pub settings: Arc<dyn SettingsProvider>,
    /// 会话作用域设置解析器。
    pub scope_resolver: Arc<dyn SessionSettingsResolver>,
    /// turn 协调器。
    pub turns: Arc<TurnRegistry>,
}

impl DefaultCheckpointManager {
    /// 使用装配依赖创建默认检查点管理器。
    pub fn new(deps: CheckpointManagerDeps) -> Self {
        let CheckpointManagerDeps {
            repositories,
            clock,
            ids,
            backend,
            settings,
            scope_resolver,
            turns,
        } = deps;
        Self {
            repositories,
            clock,
            ids,
            backend,
            settings,
            scope_resolver,
            turns,
        }
    }

    pub(super) async fn load_session(&self, session_id: &str) -> Result<Session, CheckpointError> {
        self.repositories
            .sessions
            .get_session(session_id)
            .await?
            .ok_or_else(|| CheckpointError::SessionNotFound(session_id.to_owned()))
    }

    pub(super) async fn resolve_settings(
        &self,
        session: &Session,
    ) -> Result<Arc<HarnessSettings>, CheckpointError> {
        let resolved = self
            .scope_resolver
            .resolve(session, self.settings.snapshot())
            .await
            .map_err(|error| CheckpointError::Settings(error.to_string()))?;
        Ok(resolved.settings)
    }

    pub(super) fn acquire_exclusive(
        &self,
        session_id: &str,
    ) -> Result<SessionExclusiveGuard, CheckpointError> {
        self.turns
            .try_acquire_exclusive(session_id)
            .map_err(|_| CheckpointError::Conflict("会话存在活动 turn 或独占操作".to_owned()))
    }

    /// 启动恢复：将未完成恢复操作标记为 `interrupted`，不自动重放文件修改。
    pub async fn recover_interrupted_restores(&self) -> Result<u64, CheckpointError> {
        let incomplete = self
            .repositories
            .checkpoints
            .list_incomplete_restores()
            .await?;
        let now = self.clock.now_ms();
        let count = incomplete.len() as u64;
        for record in incomplete {
            tracing::warn!(
                restore_id = %record.id,
                session_id = %record.session_id,
                "发现未完成检查点恢复，标记为 interrupted"
            );
            self.repositories
                .checkpoints
                .update_restore_status(
                    &record.id,
                    crate::domain::repositories::CheckpointRestoreStatus::Interrupted,
                    Some(super::types::ERROR_CODE_INTERRUPTED),
                    now,
                )
                .await?;
        }
        Ok(count)
    }
}

impl CheckpointManager for DefaultCheckpointManager {
    fn capture_turn_checkpoint(
        &self,
        context: TurnCheckpointContext,
    ) -> CheckpointFuture<
        '_,
        Result<Option<crate::domain::repositories::CheckpointDraft>, CheckpointError>,
    > {
        Box::pin(async move { self.capture_turn(context).await })
    }

    fn create_manual(
        &self,
        session_id: &str,
        label: Option<String>,
    ) -> CheckpointFuture<'_, Result<CheckpointRecord, CheckpointError>> {
        let session_id = session_id.to_owned();
        Box::pin(async move { self.create_manual_checkpoint(&session_id, label).await })
    }

    fn list(
        &self,
        session_id: &str,
    ) -> CheckpointFuture<'_, Result<Vec<CheckpointRecord>, CheckpointError>> {
        let session_id = session_id.to_owned();
        Box::pin(async move {
            self.repositories
                .checkpoints
                .list(&session_id)
                .await
                .map_err(CheckpointError::from)
        })
    }

    fn preview(
        &self,
        session_id: &str,
        checkpoint_id: &str,
    ) -> CheckpointFuture<'_, Result<oc_protocol::CheckpointPreview, CheckpointError>> {
        let session_id = session_id.to_owned();
        let checkpoint_id = checkpoint_id.to_owned();
        Box::pin(async move { self.preview_checkpoint(&session_id, &checkpoint_id).await })
    }

    fn restore(
        &self,
        request: RestoreCheckpointRequest,
    ) -> CheckpointFuture<'_, Result<CheckpointRestoreOutcome, CheckpointError>> {
        Box::pin(async move { self.restore_checkpoint(request).await })
    }

    fn delete(
        &self,
        session_id: &str,
        checkpoint_id: &str,
    ) -> CheckpointFuture<'_, Result<bool, CheckpointError>> {
        let session_id = session_id.to_owned();
        let checkpoint_id = checkpoint_id.to_owned();
        Box::pin(async move { self.delete_checkpoint(&session_id, &checkpoint_id).await })
    }

    fn recover_interrupted_restores(&self) -> CheckpointFuture<'_, Result<u64, CheckpointError>> {
        Box::pin(async move { DefaultCheckpointManager::recover_interrupted_restores(self).await })
    }
}
