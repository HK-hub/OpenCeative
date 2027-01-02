//! 评测场景执行辅助：隔离工作区准备/清理、内存会话装配、事件分页与结果构建。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use oc_protocol::{ApprovalDecision, CreateSessionParams, Event, EventKind};

use crate::domain::error::StoreError;
use crate::domain::models::ModelCallRecord;
use crate::domain::repositories::Repositories;
use crate::harness::approval::AutoApprovalGateway;
use crate::harness::driver::{AgentLoopDeps, StateMachineAgentLoop};
use crate::harness::hooks::HookRegistry;
use crate::harness::policy::{RulePolicyEvaluator, default_code_rules};
use crate::harness::provider::ChatProvider;
use crate::harness::settings::HarnessSettings;
use crate::harness::tools::InMemoryToolRegistry;

use super::runner::EvalRunnerOptions;
use super::trials::EvalTrialSummary;
use super::types::{EvalError, EvalScenario, EvalScenarioResult, validate_workspace_relative_path};

/// 评测临时工作区目录前缀。
const EVAL_WORKSPACE_PREFIX: &str = "opencreative-eval";
/// 评测内存库中注册的项目名称。
const EVAL_PROJECT_NAME: &str = "eval";
/// 事件分页读取单页上限（与 Core 事件上限一致）。
const EVAL_EVENT_PAGE_LIMIT: u32 = 1_000;
/// 事件分页读取最大页数，防止异常情况下无限循环。
const MAX_EVAL_EVENT_PAGES: usize = 64;

/// 已准备的隔离场景工作区；`cleanup_root` 为可安全删除的独占目录。
pub(super) struct PreparedWorkspace {
    pub(super) workspace: PathBuf,
    pub(super) cleanup_root: PathBuf,
}

/// 在临时或指定根目录下创建带随机隔离目录的场景工作区并写入 fixture。
pub(super) fn prepare_workspace(
    options: &EvalRunnerOptions,
    scenario: &EvalScenario,
) -> Result<PreparedWorkspace, EvalError> {
    let base = options
        .workspace_root
        .clone()
        .unwrap_or_else(std::env::temp_dir);
    let cleanup_root = base.join(format!(
        "{EVAL_WORKSPACE_PREFIX}-{}-{}",
        scenario.id,
        uuid::Uuid::new_v4()
    ));
    let workspace = cleanup_root.join("workspace");
    if let Err(error) = write_workspace_files(&workspace, scenario) {
        cleanup_workspace(&cleanup_root);
        return Err(error);
    }
    Ok(PreparedWorkspace {
        workspace,
        cleanup_root,
    })
}

/// 删除评测独占工作区根目录；不存在视为成功。
pub(super) fn cleanup_workspace(root: &Path) {
    if let Err(error) = std::fs::remove_dir_all(root)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(error = %error, path = %root.display(), "清理评测工作区失败");
    }
}

/// 注册临时项目并创建评测会话，返回会话标识。
pub(super) async fn create_session(
    repositories: &Repositories,
    scenario: &EvalScenario,
    workspace: &Path,
) -> Result<String, EvalError> {
    let project = repositories
        .projects
        .add_project(
            workspace.to_string_lossy().into_owned(),
            EVAL_PROJECT_NAME.to_owned(),
        )
        .await
        .map_err(store_error)?;
    let session = repositories
        .sessions
        .create_session(CreateSessionParams {
            project_id: project.id,
            title: scenario.id.clone(),
            mode: None,
            agent_profile: None,
            cwd: None,
            additional_dirs: Vec::new(),
            worktree: None,
        })
        .await
        .map_err(store_error)?;
    Ok(session.id)
}

/// 用生产 AgentLoop 与注入 Provider 装配评测运行单元。
pub(super) fn build_loop(
    repositories: &Repositories,
    provider: Arc<dyn ChatProvider>,
    settings: HarnessSettings,
) -> StateMachineAgentLoop {
    StateMachineAgentLoop::new(AgentLoopDeps {
        repositories: repositories.clone(),
        provider,
        tools: Arc::new(InMemoryToolRegistry::builtin_code()),
        policy: Arc::new(RulePolicyEvaluator::new(default_code_rules())),
        approvals: Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
        settings: Arc::new(settings),
        hooks: Arc::new(HookRegistry::empty()),
    })
}

/// 分页读取会话完整事件流（按序号升序）。
pub(super) async fn load_events(
    repositories: &Repositories,
    session_id: &str,
) -> Result<Vec<Event>, EvalError> {
    let mut events = Vec::new();
    let mut after_seq = 0_u64;
    for _ in 0..MAX_EVAL_EVENT_PAGES {
        let page = repositories
            .events
            .list_events(session_id, after_seq, EVAL_EVENT_PAGE_LIMIT)
            .await
            .map_err(store_error)?;
        let next_after_seq = page.next_after_seq;
        let empty = page.events.is_empty();
        events.extend(page.events);
        if empty || next_after_seq <= after_seq {
            break;
        }
        after_seq = next_after_seq;
    }
    Ok(events)
}

/// 统计 `ToolCallStarted` 事件数量作为工具调用次数。
pub(super) fn count_tool_calls(events: &[Event]) -> u32 {
    let count = events
        .iter()
        .filter(|event| event.kind == EventKind::ToolCallStarted)
        .count();
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// 从账本与工具调用计数构建场景结果（延迟由调用方回填）。
pub(super) fn build_result(
    scenario: &EvalScenario,
    failures: Vec<String>,
    model_calls: &[ModelCallRecord],
    tool_calls: u32,
) -> EvalScenarioResult {
    let sum = |field: fn(&ModelCallRecord) -> u64| -> u64 {
        model_calls
            .iter()
            .map(field)
            .fold(0_u64, u64::saturating_add)
    };
    let passed = failures.is_empty();
    EvalScenarioResult {
        scenario_id: scenario.id.clone(),
        name: scenario.name.clone(),
        passed,
        failures,
        model_calls: u32::try_from(model_calls.len()).unwrap_or(u32::MAX),
        tool_calls,
        input_tokens: sum(|record| record.input_tokens),
        output_tokens: sum(|record| record.output_tokens),
        cache_read_tokens: sum(|record| record.cache_read_tokens),
        cache_write_tokens: sum(|record| record.cache_write_tokens),
        cost_micros: sum(|record| record.total_cost_micros),
        latency_ms: 0,
        trial_summary: EvalTrialSummary {
            trials: 1,
            passed: u32::from(passed),
            pass_at_k: None,
            judge: None,
        },
    }
}

/// 返回自 `started` 起的墙钟毫秒数（饱和转换）。
pub(super) fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

pub(super) fn store_error(error: StoreError) -> EvalError {
    EvalError::Store(error.to_string())
}

fn write_workspace_files(workspace: &Path, scenario: &EvalScenario) -> Result<(), EvalError> {
    std::fs::create_dir_all(workspace).map_err(workspace_error)?;
    for (relative, content) in &scenario.workspace_files {
        validate_workspace_relative_path(relative)?;
        let target = workspace.join(relative);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(workspace_error)?;
        }
        std::fs::write(&target, content).map_err(workspace_error)?;
    }
    Ok(())
}

fn workspace_error(error: std::io::Error) -> EvalError {
    EvalError::Workspace(error.to_string())
}
