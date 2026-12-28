//! 计划审批握手：teammate 阻塞提交计划，lead 明确批准或拒绝。

use std::time::Duration;

use tokio::sync::{oneshot, watch};

use super::delivery;
use super::error::TeamError;
use super::manager::{ControlMessage, DefaultTeamManager};
use super::message;
use super::requests::{
    TeamPlanDecision, TeamPlanResolveRequest, TeamPlanSubmitRequest, TeamRequest, TeamRequestDraft,
    TeamRequestInsert, TeamRequestKind, TeamRequestResolution, TeamRequestStatus,
};
use super::state::lock_plan_waiters;
use super::types::{TEAM_LEAD_NAME, TeamMessageKind};
use super::validation::{validate_message_content, validate_optional_text};

/// teammate 提交计划并阻塞等待 lead 审批；超时/取消均 fail closed。
pub(super) async fn submit_plan(
    manager: &DefaultTeamManager,
    request: TeamPlanSubmitRequest,
    cancel: &mut watch::Receiver<bool>,
) -> Result<TeamPlanDecision, TeamError> {
    if !manager.runtime.settings.team.enabled {
        return Err(TeamError::Disabled);
    }
    let membership = manager.require_membership(&request.session_id).await?;
    let Some(member) = membership.member.as_ref() else {
        return Err(TeamError::InvalidRequest(
            "只有团队成员可以提交计划".to_owned(),
        ));
    };
    let max_chars = manager.runtime.settings.team.max_message_chars;
    let plan = validate_message_content(&request.plan, max_chars)?;
    let summary = validate_optional_text(request.summary, max_chars, "计划摘要 summary ")?;
    let row = create_plan_request(manager, &membership.team.lead_session_id, member, &plan).await?;
    let mut rx = register_plan_waiter(manager, &row.id);
    if let Err(error) = dispatch_plan_request(manager, member, &row, summary.as_deref()).await {
        clear_plan_waiter(manager, &row.id);
        let _ = cancel_plan_row(manager, &row.id, "计划请求发送失败").await;
        return Err(error);
    }
    let timeout_ms = manager.runtime.settings.team.plan_approval_timeout_ms;
    let result = wait_plan_decision(manager, &row, &mut rx, cancel, timeout_ms).await;
    clear_plan_waiter(manager, &row.id);
    result
}

/// lead 批准或拒绝计划请求，并唤醒阻塞等待的 teammate。
pub(super) async fn resolve_plan(
    manager: &DefaultTeamManager,
    request: TeamPlanResolveRequest,
) -> Result<TeamPlanDecision, TeamError> {
    if !manager.runtime.settings.team.enabled {
        return Err(TeamError::Disabled);
    }
    let membership = manager.require_membership(&request.lead_session_id).await?;
    if membership.member.is_some() {
        return Err(TeamError::InvalidRequest(
            "只有团队 lead 可以审批计划".to_owned(),
        ));
    }
    let row = load_plan_row(
        manager,
        &request.request_id,
        &membership.team.lead_session_id,
    )
    .await?;
    let feedback = validate_optional_text(
        request.feedback,
        manager.runtime.settings.team.max_message_chars,
        "审批反馈 feedback ",
    )?;
    let Some(tx) = lock_plan_waiters(&manager.plan_waiters).remove(&row.id) else {
        let _ = cancel_plan_row(manager, &row.id, "计划提交方已不再等待").await;
        return Err(TeamError::RequestNotPending(row.id));
    };
    if tx.is_closed() {
        let _ = cancel_plan_row(manager, &row.id, "计划提交方已不再等待").await;
        return Err(TeamError::RequestNotPending(row.id));
    }
    let status = if request.approve {
        TeamRequestStatus::Approved
    } else {
        TeamRequestStatus::Rejected
    };
    let now = manager.runtime.clock.now_ms();
    let resolution = manager
        .runtime
        .repositories
        .team_requests
        .resolve_request(&row.id, status, feedback.clone(), now)
        .await?;
    finish_plan_resolution(&row.id, resolution, request.approve, feedback, tx)
}

async fn create_plan_request(
    manager: &DefaultTeamManager,
    team_id: &str,
    member: &super::types::TeamMember,
    plan: &str,
) -> Result<TeamRequest, TeamError> {
    let now = manager.runtime.clock.now_ms();
    let draft = TeamRequestDraft {
        team_id: team_id.to_owned(),
        kind: TeamRequestKind::PlanApproval,
        requester_session_id: member.session_id.clone(),
        requester_name: member.name.clone(),
        target_session_id: team_id.to_owned(),
        target_name: TEAM_LEAD_NAME.to_owned(),
        payload: plan.to_owned(),
        created_at_ms: now,
        expires_at_ms: Some(
            now.saturating_add(manager.runtime.settings.team.plan_approval_timeout_ms),
        ),
    };
    match manager
        .runtime
        .repositories
        .team_requests
        .create_request(draft)
        .await?
    {
        TeamRequestInsert::Created(row) => Ok(*row),
        TeamRequestInsert::DuplicatePending => Err(TeamError::RequestPending),
    }
}

fn register_plan_waiter(
    manager: &DefaultTeamManager,
    request_id: &str,
) -> oneshot::Receiver<TeamPlanDecision> {
    let (tx, rx) = oneshot::channel();
    lock_plan_waiters(&manager.plan_waiters).insert(request_id.to_owned(), tx);
    rx
}

fn clear_plan_waiter(manager: &DefaultTeamManager, request_id: &str) {
    lock_plan_waiters(&manager.plan_waiters).remove(request_id);
}

async fn dispatch_plan_request(
    manager: &DefaultTeamManager,
    member: &super::types::TeamMember,
    row: &TeamRequest,
    summary: Option<&str>,
) -> Result<(), TeamError> {
    let content = message::plan_request_content(&row.id, &member.name, summary, &row.payload);
    manager
        .enqueue_control(ControlMessage {
            team_id: &row.team_id,
            sender_session_id: &member.session_id,
            sender_name: &member.name,
            recipient_session_id: &row.team_id,
            recipient_name: TEAM_LEAD_NAME,
            kind: TeamMessageKind::PlanApprovalRequest,
            content,
        })
        .await?;
    delivery::spawn_lead_delivery(manager.runtime.clone(), row.team_id.clone());
    Ok(())
}

async fn wait_plan_decision(
    manager: &DefaultTeamManager,
    row: &TeamRequest,
    rx: &mut oneshot::Receiver<TeamPlanDecision>,
    cancel: &mut watch::Receiver<bool>,
    timeout_ms: u64,
) -> Result<TeamPlanDecision, TeamError> {
    if *cancel.borrow() {
        let _ = cancel_plan_row(manager, &row.id, "计划提交方已取消").await;
        return Err(TeamError::Cancelled);
    }
    tokio::select! {
        decision = rx => decision.map_err(|_| TeamError::RequestNotPending(row.id.clone())),
        _ = tokio::time::sleep(Duration::from_millis(timeout_ms)) => {
            let _ = expire_plan_row(manager, &row.id).await;
            Err(TeamError::RequestExpired(row.id.clone()))
        }
        _ = cancel.changed() => {
            let _ = cancel_plan_row(manager, &row.id, "计划提交方已取消").await;
            Err(TeamError::Cancelled)
        }
    }
}

async fn expire_plan_row(
    manager: &DefaultTeamManager,
    request_id: &str,
) -> Result<TeamRequestResolution, TeamError> {
    manager
        .runtime
        .repositories
        .team_requests
        .resolve_request(
            request_id,
            TeamRequestStatus::Expired,
            Some("等待 lead 审批超时".to_owned()),
            manager.runtime.clock.now_ms(),
        )
        .await
        .map_err(TeamError::from)
}

async fn cancel_plan_row(
    manager: &DefaultTeamManager,
    request_id: &str,
    reason: &str,
) -> Result<TeamRequestResolution, TeamError> {
    manager
        .runtime
        .repositories
        .team_requests
        .resolve_request(
            request_id,
            TeamRequestStatus::Cancelled,
            Some(reason.to_owned()),
            manager.runtime.clock.now_ms(),
        )
        .await
        .map_err(TeamError::from)
}

async fn load_plan_row(
    manager: &DefaultTeamManager,
    request_id: &str,
    team_id: &str,
) -> Result<TeamRequest, TeamError> {
    let id = request_id.trim();
    if id.is_empty() {
        return Err(TeamError::InvalidRequest("request_id 不能为空".to_owned()));
    }
    let row = manager
        .runtime
        .repositories
        .team_requests
        .get_request(id)
        .await?
        .ok_or_else(|| TeamError::RequestNotFound(id.to_owned()))?;
    if row.kind != TeamRequestKind::PlanApproval
        || row.team_id != team_id
        || row.target_session_id != team_id
    {
        return Err(TeamError::InvalidRequest(
            "计划请求与当前团队不匹配".to_owned(),
        ));
    }
    match row.status {
        TeamRequestStatus::Pending => Ok(row),
        TeamRequestStatus::Expired => Err(TeamError::RequestExpired(id.to_owned())),
        _ => Err(TeamError::RequestNotPending(id.to_owned())),
    }
}

fn finish_plan_resolution(
    request_id: &str,
    resolution: TeamRequestResolution,
    approved: bool,
    feedback: Option<String>,
    tx: oneshot::Sender<TeamPlanDecision>,
) -> Result<TeamPlanDecision, TeamError> {
    match resolution {
        TeamRequestResolution::Resolved(_) => {
            let decision = TeamPlanDecision {
                request_id: request_id.to_owned(),
                approved,
                feedback,
            };
            drop(tx.send(decision.clone()));
            Ok(decision)
        }
        TeamRequestResolution::Expired(_) => {
            drop(tx.send(TeamPlanDecision {
                request_id: request_id.to_owned(),
                approved: false,
                feedback: Some("计划审批请求已过期".to_owned()),
            }));
            Err(TeamError::RequestExpired(request_id.to_owned()))
        }
        TeamRequestResolution::NotFound => Err(TeamError::RequestNotFound(request_id.to_owned())),
        TeamRequestResolution::AlreadyResolved(_) => {
            drop(tx.send(TeamPlanDecision {
                request_id: request_id.to_owned(),
                approved: false,
                feedback: Some("计划审批请求已失效".to_owned()),
            }));
            Err(TeamError::RequestNotPending(request_id.to_owned()))
        }
    }
}
