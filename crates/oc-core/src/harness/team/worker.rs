//! 持久 teammate worker：执行初始任务、空闲等待邮箱、消费消息并回传结果。

use std::sync::Arc;
use std::time::Duration;

use oc_agent::LoopStrategy;
use oc_protocol::{TurnResultStatus, TurnStartResult};
use tokio::sync::{Notify, watch};

use crate::harness::agent::{Agent, AgentBuildContext, AgentDefinition, AgentKind, ReActAgent};
use crate::harness::approval::{ApprovalGateway, SessionApprovalProxy};
use crate::harness::driver::{AgentLoop, LoopRequest, TurnGuard};
use crate::harness::error::HarnessError;
use std::path::PathBuf;

use crate::harness::tasks::TaskOwner;

use super::delivery;
use super::error::TeamError;
use super::message;
use super::prompt;
use super::runtime::TeamRuntime;
use super::state::{WorkerMap, remove_worker};
use super::task_turn::{self, TaskTurn, TaskTurnOutcome};
use super::tool_scope::TeamToolRegistry;
use super::types::{
    MAX_TEAM_INBOX_BATCH, TEAM_LEAD_NAME, TeamMemberStatus, TeamMessageDraft, TeamMessageKind,
    TeamMessagePriority,
};

struct TurnInput {
    prompt: String,
    cwd_override: Option<PathBuf>,
    cancel: watch::Receiver<bool>,
    guard: TurnGuard,
}

enum WorkItem {
    Prompt(String),
    Task(TaskTurn),
}

/// 单个 teammate worker 的运行上下文。
pub(super) struct TeammateWorkerContext {
    pub(super) runtime: TeamRuntime,
    pub(super) team_id: String,
    pub(super) session_id: String,
    pub(super) name: String,
    pub(super) role: String,
    pub(super) initial_prompt: String,
    pub(super) shutdown_rx: watch::Receiver<bool>,
    pub(super) graceful_rx: watch::Receiver<bool>,
    pub(super) wake: Arc<Notify>,
    pub(super) workers: WorkerMap,
}

/// 运行 teammate 多轮循环，直到被关闭或执行失败；退出时清理 worker 登记。
pub(super) async fn run_teammate(mut ctx: TeammateWorkerContext) {
    let loop_impl = match build_teammate_loop(&ctx).await {
        Ok(loop_impl) => loop_impl,
        Err(error) => {
            tracing::warn!(session_id = %ctx.session_id, name = %ctx.name, error = %error, "构建 teammate 循环失败");
            report_result(&ctx, "", Some(&error.to_string())).await;
            finish_worker(&ctx, TeamMemberStatus::Failed).await;
            return;
        }
    };
    let mut initial_prompt = Some(ctx.initial_prompt.clone());
    let mut last_task_id: Option<String> = None;
    let mut final_status = TeamMemberStatus::Cancelled;
    loop {
        let input = match next_turn_input(&mut ctx, &mut initial_prompt, &mut last_task_id).await {
            Ok(Some(input)) => input,
            Ok(None) => break,
            Err(error) => {
                tracing::warn!(session_id = %ctx.session_id, name = %ctx.name, error = %error, "teammate 读取邮箱失败");
                report_result(&ctx, "", Some(&error.to_string())).await;
                final_status = TeamMemberStatus::Failed;
                break;
            }
        };
        set_status(&ctx, TeamMemberStatus::Running).await;
        let result = run_input(&loop_impl, &ctx, input).await;
        if *ctx.shutdown_rx.borrow() {
            break;
        }
        if *ctx.graceful_rx.borrow() {
            final_status = TeamMemberStatus::Stopped;
            break;
        }
        if let Some(status) = handle_turn_result(&ctx, result).await {
            final_status = status;
            break;
        }
    }
    finish_worker(&ctx, final_status).await;
}

async fn run_input(
    loop_impl: &Arc<dyn AgentLoop>,
    ctx: &TeammateWorkerContext,
    input: TurnInput,
) -> Result<TurnStartResult, HarnessError> {
    let result = loop_impl
        .run(
            LoopRequest {
                session_id: ctx.session_id.clone(),
                prompt: input.prompt,
                cwd_override: input.cwd_override,
                model_policy: None,
            },
            input.cancel,
        )
        .await;
    drop(input.guard);
    result
}

async fn handle_turn_result(
    ctx: &TeammateWorkerContext,
    result: Result<TurnStartResult, HarnessError>,
) -> Option<TeamMemberStatus> {
    match result {
        Ok(outcome) if outcome.status == TurnResultStatus::Completed => {
            report_result(ctx, &outcome.final_response, None).await;
            None
        }
        Ok(_) | Err(HarnessError::Cancelled) => {
            report_result(ctx, "", Some("本轮被取消")).await;
            Some(TeamMemberStatus::Cancelled)
        }
        Err(error) => {
            let reason = error.to_string();
            report_result(ctx, "", Some(&reason)).await;
            Some(TeamMemberStatus::Failed)
        }
    }
}

async fn next_turn_input(
    ctx: &mut TeammateWorkerContext,
    initial_prompt: &mut Option<String>,
    last_task_id: &mut Option<String>,
) -> Result<Option<TurnInput>, TeamError> {
    loop {
        if *ctx.shutdown_rx.borrow() {
            return Ok(None);
        }
        if let Some(prompt) = initial_prompt.take() {
            let Some((cancel, guard)) = acquire_turn_guard(ctx).await? else {
                return Ok(None);
            };
            return Ok(Some(TurnInput {
                prompt,
                cwd_override: None,
                cancel,
                guard,
            }));
        }
        let Some((cancel, guard)) = acquire_turn_guard(ctx).await? else {
            return Ok(None);
        };
        match next_work_item(ctx, last_task_id).await? {
            Some(WorkItem::Prompt(prompt)) => {
                return Ok(Some(TurnInput {
                    prompt,
                    cwd_override: None,
                    cancel,
                    guard,
                }));
            }
            Some(WorkItem::Task(turn)) => {
                *last_task_id = Some(turn.task_id);
                return Ok(Some(TurnInput {
                    prompt: turn.prompt,
                    cwd_override: turn.cwd_override,
                    cancel,
                    guard,
                }));
            }
            None => {}
        }
        drop(guard);
        set_status(ctx, TeamMemberStatus::Idle).await;
        if wait_for_work(ctx).await {
            return Ok(None);
        }
    }
}

/// 取下一项工作：邮箱/协议消息优先，其次任务认领/恢复。
async fn next_work_item(
    ctx: &TeammateWorkerContext,
    last_task_id: &mut Option<String>,
) -> Result<Option<WorkItem>, TeamError> {
    let messages = ctx
        .runtime
        .repositories
        .team
        .claim_pending_messages(
            &ctx.session_id,
            MAX_TEAM_INBOX_BATCH,
            ctx.runtime.clock.now_ms(),
        )
        .await?;
    if !messages.is_empty() {
        return Ok(Some(WorkItem::Prompt(message::format_inbox_prompt(
            &messages,
        ))));
    }
    match task_turn::next_task_turn(ctx, last_task_id.as_deref()).await? {
        Some(TaskTurnOutcome::Ready(turn)) => Ok(Some(WorkItem::Task(turn))),
        Some(TaskTurnOutcome::Unusable { task_id }) => {
            tracing::warn!(
                session_id = %ctx.session_id,
                task_id = %task_id,
                "worktree 任务不可执行，保持认领等待人工处理"
            );
            *last_task_id = Some(task_id);
            Ok(None)
        }
        None => Ok(None),
    }
}

/// 等待唤醒或关闭；开启自动认领时按 `team.idle_poll_ms` 定时唤醒以重新扫描任务板。
async fn wait_for_work(ctx: &mut TeammateWorkerContext) -> bool {
    let team = ctx.runtime.team();
    if team.auto_claim_tasks {
        let poll_ms = team.idle_poll_ms;
        tokio::select! {
            _ = ctx.wake.notified() => false,
            changed = ctx.shutdown_rx.changed() => changed.is_err() || *ctx.shutdown_rx.borrow(),
            _ = tokio::time::sleep(Duration::from_millis(poll_ms)) => false,
        }
    } else {
        tokio::select! {
            _ = ctx.wake.notified() => false,
            changed = ctx.shutdown_rx.changed() => changed.is_err() || *ctx.shutdown_rx.borrow(),
        }
    }
}

async fn acquire_turn_guard(
    ctx: &TeammateWorkerContext,
) -> Result<Option<(watch::Receiver<bool>, TurnGuard)>, TeamError> {
    loop {
        if *ctx.shutdown_rx.borrow() {
            return Ok(None);
        }
        match ctx.runtime.turns.try_start(&ctx.session_id) {
            Ok(started) => return Ok(Some(started)),
            Err(HarnessError::ActiveTurnExists) => {
                ctx.runtime.turns.wait_idle(&ctx.session_id).await;
            }
            Err(error) => return Err(TeamError::Internal(error.to_string())),
        }
    }
}

async fn build_teammate_loop(ctx: &TeammateWorkerContext) -> Result<Arc<dyn AgentLoop>, TeamError> {
    let (system_prompt, allowed) = load_teammate_prompt(ctx).await?;
    let scoped_tools: Arc<dyn crate::harness::tools::ToolRegistry> =
        Arc::new(TeamToolRegistry::for_teammate(
            Arc::clone(&ctx.runtime.tools),
            Arc::clone(&ctx.runtime.repositories.tasks),
            ctx.team_id.clone(),
            TaskOwner::new(ctx.session_id.clone(), Some(ctx.name.clone())),
            allowed.clone(),
        ));
    let definition = AgentDefinition {
        id: format!("teammate:{}", ctx.name),
        kind: AgentKind::ReAct,
        name: ctx.name.clone(),
        description: ctx.role.clone(),
        strategy: LoopStrategy::ReAct,
        system_prompt: Some(system_prompt),
        allowed_tools: Some(allowed),
    };
    let context = AgentBuildContext {
        repositories: ctx.runtime.repositories.clone(),
        provider: Arc::clone(&ctx.runtime.provider),
        tools: scoped_tools,
        policy: Arc::clone(&ctx.runtime.policy),
        approvals: teammate_approvals(ctx),
        settings: prompt::teammate_settings_provider(Arc::clone(&ctx.runtime.settings)),
        hooks: Arc::clone(&ctx.runtime.hooks),
        runtime: Arc::clone(&ctx.runtime.loop_runtime),
    };
    Ok(ReActAgent::new(definition, context).build_loop())
}

fn teammate_approvals(ctx: &TeammateWorkerContext) -> Arc<dyn ApprovalGateway> {
    if !ctx.runtime.team().permission_bubbling {
        return Arc::clone(&ctx.runtime.approvals);
    }
    Arc::new(SessionApprovalProxy::new(
        Arc::clone(&ctx.runtime.approvals),
        ctx.runtime.repositories.clone(),
        ctx.team_id.clone(),
        ctx.session_id.clone(),
        ctx.name.clone(),
    ))
}

async fn load_teammate_prompt(
    ctx: &TeammateWorkerContext,
) -> Result<(String, Vec<String>), TeamError> {
    let session = ctx
        .runtime
        .repositories
        .sessions
        .get_session(&ctx.session_id)
        .await?
        .ok_or_else(|| TeamError::SessionNotFound(ctx.session_id.clone()))?;
    let team = ctx
        .runtime
        .repositories
        .team
        .get_team(&ctx.team_id)
        .await?
        .ok_or(TeamError::NoTeam)?;
    let members = ctx
        .runtime
        .repositories
        .team
        .list_members(&ctx.team_id)
        .await?;
    let settings = ctx.runtime.current_settings();
    let system_prompt = prompt::render_teammate_system_prompt(
        &settings,
        &session.cwd,
        &team.name,
        &ctx.name,
        &ctx.role,
        &members,
        &ctx.session_id,
    );
    let all_names = ctx.runtime.tools.names();
    let allowed = prompt::teammate_allowed_tools(&all_names);
    Ok((system_prompt, allowed))
}

async fn report_result(ctx: &TeammateWorkerContext, response: &str, error: Option<&str>) {
    let content = message::result_content(response, error, ctx.runtime.team().max_message_chars);
    let draft = TeamMessageDraft {
        team_id: ctx.team_id.clone(),
        sender_session_id: ctx.session_id.clone(),
        sender_name: ctx.name.clone(),
        recipient_session_id: ctx.team_id.clone(),
        recipient_name: TEAM_LEAD_NAME.to_owned(),
        kind: TeamMessageKind::Result,
        priority: TeamMessagePriority::Peer,
        content,
        created_at_ms: ctx.runtime.clock.now_ms(),
    };
    match ctx
        .runtime
        .repositories
        .team
        .enqueue_messages(vec![draft])
        .await
    {
        Ok(_) => delivery::spawn_lead_delivery(ctx.runtime.clone(), ctx.team_id.clone()),
        Err(error) => tracing::warn!(error = %error, "teammate 结果写入 lead 邮箱失败"),
    }
}

async fn set_status(ctx: &TeammateWorkerContext, status: TeamMemberStatus) {
    if let Err(error) = ctx
        .runtime
        .repositories
        .team
        .update_member_status(&ctx.session_id, status, ctx.runtime.clock.now_ms())
        .await
    {
        tracing::warn!(error = %error, session_id = %ctx.session_id, "更新 teammate 状态失败");
    }
}

async fn finish_worker(ctx: &TeammateWorkerContext, status: TeamMemberStatus) {
    if let Err(error) = ctx
        .runtime
        .repositories
        .tasks
        .release_owned_by(&ctx.team_id, &ctx.session_id)
        .await
    {
        tracing::warn!(error = %error, session_id = %ctx.session_id, "释放 teammate 名下任务失败");
    }
    set_status(ctx, status).await;
    remove_worker(&ctx.workers, &ctx.session_id);
}
