//! 默认会话分叉服务：校验编排、边界规划、工作区准备、配置复制与事务提交。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use oc_protocol::{
    CheckpointWorkspaceStatus, Session, SessionForkBoundary, SessionForkParams,
    SessionForkWorkspace, TodoItem, WorktreeRef,
};
use serde_json::Value;

use crate::config_system::{KEY_HARNESS_DEFAULT_MODEL, KEY_PERMISSION_MODE};
use crate::domain::repositories::{
    CheckpointRecord, ForkSessionPlan, Repositories, with_unit_of_work,
};
use crate::harness::agent::AgentRegistry;
use crate::harness::clock::{Clock, IdGenerator};
use crate::harness::driver::TurnRegistry;
use crate::harness::mode::ModeRegistry;
use crate::harness::session_fork::error::ForkError;
use crate::harness::session_fork::planner::plan_boundary;
use crate::harness::session_fork::planning::{
    copy_session_config, fork_checkpoint_plan, message_copy, set_override,
};
use crate::harness::session_fork::ports::{
    ForkFuture, ForkWorkspaceProvisioner, SessionForkService,
};
use crate::harness::session_fork::types::{BoundaryPlan, ForkWorkspacePlan, ProvisionedWorkspace};
use crate::harness::session_fork::validation::{
    canonical_dir, resolve_title, same_path, validate_mode, validate_model,
    validate_permission_mode, validate_profile, workspace_mode,
};

/// 默认会话分叉服务。
pub struct DefaultSessionForkService {
    repositories: Repositories,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGenerator>,
    turns: Arc<TurnRegistry>,
    modes: Arc<ModeRegistry>,
    agents: Arc<AgentRegistry>,
    provisioner: Arc<dyn ForkWorkspaceProvisioner>,
}

/// 默认会话分叉服务的装配依赖。
pub struct SessionForkDeps {
    /// 仓储集合。
    pub repositories: Repositories,
    /// 时钟。
    pub clock: Arc<dyn Clock>,
    /// ID 生成器。
    pub ids: Arc<dyn IdGenerator>,
    /// turn 协调器。
    pub turns: Arc<TurnRegistry>,
    /// 模式注册表。
    pub modes: Arc<ModeRegistry>,
    /// Agent 画像注册表。
    pub agents: Arc<AgentRegistry>,
    /// 工作区准备器。
    pub provisioner: Arc<dyn ForkWorkspaceProvisioner>,
}

impl DefaultSessionForkService {
    /// 使用装配依赖创建默认会话分叉服务。
    pub fn new(deps: SessionForkDeps) -> Self {
        let SessionForkDeps {
            repositories,
            clock,
            ids,
            turns,
            modes,
            agents,
            provisioner,
        } = deps;
        Self {
            repositories,
            clock,
            ids,
            turns,
            modes,
            agents,
            provisioner,
        }
    }
}

impl SessionForkService for DefaultSessionForkService {
    fn fork(&self, params: SessionForkParams) -> ForkFuture<'_, Result<Session, ForkError>> {
        Box::pin(async move { self.fork_inner(params).await })
    }
}

impl DefaultSessionForkService {
    async fn fork_inner(&self, params: SessionForkParams) -> Result<Session, ForkError> {
        let _guard = self
            .turns
            .try_acquire_exclusive(&params.source_session_id)
            .map_err(|_| ForkError::Conflict("源会话存在活动 turn 或独占操作".to_owned()))?;
        let source = self.load_source(&params).await?;
        let overrides = self.validate_overrides(&params, &source)?;
        let (boundary, todos, fork_base) = self.load_fork_inputs(&params, &source).await?;
        let model = overrides.model.clone();
        let permission_mode = overrides.permission_mode.clone();
        let (target_cwd, worktree, provisioned) = self
            .plan_workspace(&source, &params, overrides.explicit_cwd.clone())
            .await?;
        let target_session_id = self.ids.new_id();
        let plan = build_fork_plan(ForkPlanInput {
            params: &params,
            source: &source,
            overrides,
            boundary: &boundary,
            todos,
            fork_base: fork_base.as_ref(),
            target_cwd,
            worktree,
            target_session_id: &target_session_id,
            now: self.clock.now_ms(),
        })?;
        let result = self
            .persist_fork(plan, &source.id, &target_session_id, model, permission_mode)
            .await;
        if result.is_err()
            && let Some(provisioned) = provisioned
            && let Err(error) = self.provisioner.compensate(&provisioned).await
        {
            tracing::warn!(error = %error, "分叉事务失败后 worktree 补偿清理失败");
        }
        result
    }

    async fn load_source(&self, params: &SessionForkParams) -> Result<Session, ForkError> {
        let source = self
            .repositories
            .sessions
            .get_session(&params.source_session_id)
            .await?
            .ok_or_else(|| ForkError::SourceNotFound(params.source_session_id.clone()))?;
        if source.parent_session_id.is_some() {
            return Err(ForkError::InvalidSource(source.id.clone()));
        }
        Ok(source)
    }

    fn validate_overrides(
        &self,
        params: &SessionForkParams,
        source: &Session,
    ) -> Result<ForkOverrides, ForkError> {
        let explicit_cwd = match params.cwd.as_deref() {
            Some(raw) => Some(canonical_dir(raw)?),
            None => None,
        };
        if explicit_cwd.is_some()
            && matches!(&params.workspace, SessionForkWorkspace::NewWorktree { .. })
        {
            return Err(ForkError::InvalidOverride(
                "NewWorktree 与显式 cwd 覆盖互斥".to_owned(),
            ));
        }
        Ok(ForkOverrides {
            title: resolve_title(&source.title, params.title.clone())?,
            mode: validate_mode(params, source, &self.modes)?,
            agent_profile: validate_profile(params, source, &self.agents)?,
            model: validate_model(params.model.clone())?,
            permission_mode: validate_permission_mode(params.permission_mode.clone())?,
            explicit_cwd,
        })
    }

    async fn load_fork_inputs(
        &self,
        params: &SessionForkParams,
        source: &Session,
    ) -> Result<(BoundaryPlan, Vec<TodoItem>, Option<CheckpointRecord>), ForkError> {
        let messages = self.repositories.messages.list_messages(&source.id).await?;
        let boundary = plan_boundary(messages, &params.boundary)?;
        let current_todos = self.repositories.todos.list(&source.id).await?;
        let todos = self
            .resolve_todos(
                source,
                &boundary.boundary_head_message_id,
                &params.boundary,
                &current_todos,
            )
            .await?;
        let fork_base = self
            .repositories
            .checkpoints
            .latest_for_anchor(
                &source.id,
                boundary.boundary_head_message_id.as_deref(),
                &[CheckpointWorkspaceStatus::Captured],
            )
            .await?;
        Ok((boundary, todos, fork_base))
    }

    async fn resolve_todos(
        &self,
        source: &Session,
        boundary_head: &Option<String>,
        boundary: &SessionForkBoundary,
        current_todos: &[TodoItem],
    ) -> Result<Vec<TodoItem>, ForkError> {
        if matches!(boundary, SessionForkBoundary::End) {
            return Ok(current_todos.to_vec());
        }
        let checkpoint = self
            .repositories
            .checkpoints
            .latest_for_anchor(
                &source.id,
                boundary_head.as_deref(),
                &[
                    CheckpointWorkspaceStatus::Captured,
                    CheckpointWorkspaceStatus::Skipped,
                ],
            )
            .await?;
        match checkpoint {
            Some(checkpoint) => serde_json::from_str(&checkpoint.todos_json)
                .map_err(|error| ForkError::Store(error.into())),
            None => Ok(current_todos.to_vec()),
        }
    }

    async fn plan_workspace(
        &self,
        source: &Session,
        params: &SessionForkParams,
        explicit_cwd: Option<PathBuf>,
    ) -> Result<(String, Option<WorktreeRef>, Option<ProvisionedWorkspace>), ForkError> {
        match &params.workspace {
            SessionForkWorkspace::Inherit => {
                let target_cwd = explicit_cwd
                    .as_ref()
                    .map(|path| path.to_string_lossy().into_owned())
                    .unwrap_or_else(|| source.cwd.clone());
                let same_workspace = explicit_cwd.is_none()
                    || same_path(Path::new(&source.cwd), Path::new(&target_cwd));
                let worktree = if same_workspace {
                    source.worktree.clone()
                } else {
                    None
                };
                Ok((target_cwd, worktree, None))
            }
            SessionForkWorkspace::NewWorktree { base_branch } => {
                let provisioned = self
                    .provisioner
                    .provision(&ForkWorkspacePlan {
                        source_cwd: PathBuf::from(&source.cwd),
                        source_worktree: source.worktree.clone(),
                        base_branch: base_branch.clone(),
                    })
                    .await?;
                let cwd = provisioned.path.to_string_lossy().into_owned();
                let worktree = WorktreeRef {
                    branch: provisioned.branch.clone(),
                    base_branch: provisioned.base_branch.clone(),
                    path: cwd.clone(),
                };
                Ok((cwd, Some(worktree), Some(provisioned)))
            }
        }
    }

    async fn persist_fork(
        &self,
        plan: ForkSessionPlan,
        source_session_id: &str,
        target_session_id: &str,
        model: Option<String>,
        permission_mode: Option<String>,
    ) -> Result<Session, ForkError> {
        let source_session_id = source_session_id.to_owned();
        let target_session_id = target_session_id.to_owned();
        with_unit_of_work(
            &*self.repositories.unit_of_work,
            async |repos| -> Result<Session, ForkError> {
                let session = repos.sessions.fork_session(plan).await?;
                copy_session_config(repos, &source_session_id, &target_session_id).await?;
                if let Some(model) = model {
                    set_override(
                        repos,
                        &target_session_id,
                        KEY_HARNESS_DEFAULT_MODEL,
                        Value::String(model),
                    )
                    .await?;
                }
                if let Some(permission_mode) = permission_mode {
                    set_override(
                        repos,
                        &target_session_id,
                        KEY_PERMISSION_MODE,
                        Value::String(permission_mode),
                    )
                    .await?;
                }
                Ok(session)
            },
        )
        .await
    }
}

struct ForkOverrides {
    title: String,
    mode: String,
    agent_profile: Option<String>,
    model: Option<String>,
    permission_mode: Option<String>,
    explicit_cwd: Option<PathBuf>,
}

struct ForkPlanInput<'a> {
    params: &'a SessionForkParams,
    source: &'a Session,
    overrides: ForkOverrides,
    boundary: &'a BoundaryPlan,
    todos: Vec<TodoItem>,
    fork_base: Option<&'a CheckpointRecord>,
    target_cwd: String,
    worktree: Option<WorktreeRef>,
    target_session_id: &'a str,
    now: u64,
}

fn build_fork_plan(input: ForkPlanInput<'_>) -> Result<ForkSessionPlan, ForkError> {
    let todos_json =
        serde_json::to_string(&input.todos).map_err(|error| ForkError::Store(error.into()))?;
    let checkpoint = fork_checkpoint_plan(input.fork_base, todos_json, input.now);
    let additional_dirs = input
        .source
        .additional_dirs
        .iter()
        .filter(|dir| dir.as_str() != input.target_cwd)
        .cloned()
        .collect();
    Ok(ForkSessionPlan {
        target_session_id: input.target_session_id.to_owned(),
        source_session_id: input.source.id.clone(),
        project_id: input.source.project_id.clone(),
        title: input.overrides.title,
        mode: input.overrides.mode,
        agent_profile: input.overrides.agent_profile,
        cwd: input.target_cwd,
        additional_dirs,
        worktree: input.worktree,
        messages: input.boundary.prefix.iter().map(message_copy).collect(),
        boundary_head_source_message_id: input.boundary.boundary_head_message_id.clone(),
        boundary_kind: input.boundary.boundary_kind.to_owned(),
        workspace_mode: workspace_mode(&input.params.workspace).to_owned(),
        todos: input.todos,
        checkpoint,
        forked_at_ms: input.now,
    })
}
