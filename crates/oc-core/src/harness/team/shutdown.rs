//! 协作式 shutdown 握手：lead 请求、teammate 批准/拒绝、宽限超时强制停止。

use std::time::Duration;

use tokio::sync::{oneshot, watch};

use super::error::TeamError;
use super::manager::{ControlMessage, DefaultTeamManager};
use super::message;
use super::requests::{
    TeamRequest, TeamRequestDraft, TeamRequestInsert, TeamRequestKind, TeamRequestResolution,
    TeamRequestStatus, TeamShutdownOutcome, TeamShutdownRequest, TeamShutdownResponseRequest,
};
use super::shutdown_support::{
    clear_shutdown_waiter, ensure_waiter_active, force_stop_member, load_shutdown_row,
    notify_shutdown_waiter, outcome_from_row, resolve_shutdown_approved, resolve_shutdown_rejected,
};
use super::state::{lock_shutdown_waiters, worker_is_alive};
use super::types::{TEAM_LEAD_NAME, TeamMember, TeamMessageKind};
use super::validation::validate_optional_text;

/// 处理 lead 的协作式关闭请求，阻塞等待 teammate 响应或宽限超时。
pub(super) async fn request_shutdown(
    manager: &DefaultTeamManager,
    request: TeamShutdownRequest,
    cancel: &mut watch::Receiver<bool>,
) -> Result<TeamShutdownOutcome, TeamError> {
    if !manager.runtime.team().enabled {
        return Err(TeamError::Disabled);
    }
    let team_id = require_lead_team(manager, &request.lead_session_id).await?;
    let member = require_active_member(manager, &team_id, &request.target_name).await?;
    let reason = validate_optional_text(
        request.reason,
        manager.runtime.team().max_message_chars,
        "关闭原因 reason ",
    )?;
    let row = create_shutdown_request(manager, &team_id, &member, reason).await?;
    let mut rx = register_shutdown_waiter(manager, &row.id);
    if let Err(error) = dispatch_shutdown_request(manager, &team_id, &member, &row).await {
        clear_shutdown_waiter(manager, &row.id);
        let _ = manager
            .runtime
            .repositories
            .team_requests
            .resolve_request(
                &row.id,
                TeamRequestStatus::Cancelled,
                Some("关闭请求发送失败".to_owned()),
                manager.runtime.clock.now_ms(),
            )
            .await;
        return Err(error);
    }
    let grace_ms = manager.runtime.team().shutdown_grace_ms;
    let outcome = wait_shutdown(manager, &row, &mut rx, cancel, grace_ms).await;
    clear_shutdown_waiter(manager, &row.id);
    outcome
}

/// teammate 响应关闭请求：批准后优雅退出，拒绝必须带原因并继续工作。
pub(super) async fn respond_shutdown(
    manager: &DefaultTeamManager,
    request: TeamShutdownResponseRequest,
) -> Result<TeamShutdownOutcome, TeamError> {
    if !manager.runtime.team().enabled {
        return Err(TeamError::Disabled);
    }
    let membership = manager.require_membership(&request.session_id).await?;
    let Some(member) = membership.member.as_ref() else {
        return Err(TeamError::InvalidRequest(
            "只有团队成员可以响应关闭请求".to_owned(),
        ));
    };
    let row = load_shutdown_row(
        manager,
        &request.request_id,
        &membership.team.lead_session_id,
        &member.session_id,
    )
    .await?;
    ensure_waiter_active(manager, &row).await?;
    let outcome = if request.approve {
        resolve_shutdown_approved(manager, &row).await?
    } else {
        resolve_shutdown_rejected(manager, &row, request.reason).await?
    };
    notify_shutdown_waiter(manager, &row.id, outcome.clone());
    Ok(outcome)
}

async fn require_lead_team(
    manager: &DefaultTeamManager,
    lead_session_id: &str,
) -> Result<String, TeamError> {
    let membership = manager.require_membership(lead_session_id).await?;
    if membership.member.is_some() {
        return Err(TeamError::InvalidRequest(
            "只有团队 lead 可以发起关闭请求".to_owned(),
        ));
    }
    Ok(membership.team.lead_session_id)
}

async fn require_active_member(
    manager: &DefaultTeamManager,
    team_id: &str,
    target_name: &str,
) -> Result<TeamMember, TeamError> {
    let name = target_name.trim();
    if name.is_empty() {
        return Err(TeamError::InvalidRequest("目标成员 to 不能为空".to_owned()));
    }
    let member = manager
        .runtime
        .repositories
        .team
        .get_member_by_name(team_id, name)
        .await?
        .ok_or_else(|| TeamError::UnknownRecipient(name.to_owned()))?;
    if !member.status.is_active() || !worker_is_alive(&manager.workers, &member.session_id) {
        return Err(TeamError::MemberNotActive(member.name));
    }
    Ok(member)
}

async fn create_shutdown_request(
    manager: &DefaultTeamManager,
    team_id: &str,
    member: &TeamMember,
    reason: Option<String>,
) -> Result<TeamRequest, TeamError> {
    let now = manager.runtime.clock.now_ms();
    let draft = TeamRequestDraft {
        team_id: team_id.to_owned(),
        kind: TeamRequestKind::Shutdown,
        requester_session_id: team_id.to_owned(),
        requester_name: TEAM_LEAD_NAME.to_owned(),
        target_session_id: member.session_id.clone(),
        target_name: member.name.clone(),
        payload: reason.unwrap_or_default(),
        created_at_ms: now,
        expires_at_ms: Some(now.saturating_add(manager.runtime.team().shutdown_grace_ms)),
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

fn register_shutdown_waiter(
    manager: &DefaultTeamManager,
    request_id: &str,
) -> oneshot::Receiver<TeamShutdownOutcome> {
    let (tx, rx) = oneshot::channel();
    lock_shutdown_waiters(&manager.shutdown_waiters).insert(request_id.to_owned(), tx);
    rx
}

async fn dispatch_shutdown_request(
    manager: &DefaultTeamManager,
    team_id: &str,
    member: &TeamMember,
    row: &TeamRequest,
) -> Result<(), TeamError> {
    let reason = (!row.payload.is_empty()).then_some(row.payload.as_str());
    let content = message::shutdown_request_content(&row.id, reason);
    manager
        .enqueue_control(ControlMessage {
            team_id,
            sender_session_id: team_id,
            sender_name: TEAM_LEAD_NAME,
            recipient_session_id: &member.session_id,
            recipient_name: &member.name,
            kind: TeamMessageKind::ShutdownRequest,
            content,
        })
        .await?;
    manager.notify_worker(&member.session_id);
    Ok(())
}

async fn wait_shutdown(
    manager: &DefaultTeamManager,
    row: &TeamRequest,
    rx: &mut oneshot::Receiver<TeamShutdownOutcome>,
    cancel: &mut watch::Receiver<bool>,
    grace_ms: u64,
) -> Result<TeamShutdownOutcome, TeamError> {
    if *cancel.borrow() {
        return cancel_shutdown(manager, row).await;
    }
    tokio::select! {
        outcome = rx => outcome.map_err(|_| TeamError::Cancelled),
        _ = tokio::time::sleep(Duration::from_millis(grace_ms)) => {
            expire_shutdown(manager, row).await
        }
        _ = cancel.changed() => {
            cancel_shutdown(manager, row).await
        }
    }
}

async fn expire_shutdown(
    manager: &DefaultTeamManager,
    row: &TeamRequest,
) -> Result<TeamShutdownOutcome, TeamError> {
    let now = manager.runtime.clock.now_ms();
    let result = manager
        .runtime
        .repositories
        .team_requests
        .resolve_request(
            &row.id,
            TeamRequestStatus::Expired,
            Some("等待队友响应超时".to_owned()),
            now,
        )
        .await?;
    match result {
        TeamRequestResolution::AlreadyResolved(existing) => {
            return Ok(outcome_from_row(&existing));
        }
        TeamRequestResolution::NotFound => {
            return Err(TeamError::RequestNotFound(row.id.clone()));
        }
        TeamRequestResolution::Resolved(_) | TeamRequestResolution::Expired(_) => {}
    }
    force_stop_member(manager, &row.target_session_id, now).await;
    Ok(TeamShutdownOutcome::Expired)
}

async fn cancel_shutdown(
    manager: &DefaultTeamManager,
    row: &TeamRequest,
) -> Result<TeamShutdownOutcome, TeamError> {
    let _ = manager
        .runtime
        .repositories
        .team_requests
        .resolve_request(
            &row.id,
            TeamRequestStatus::Cancelled,
            Some("关闭请求被发起方取消".to_owned()),
            manager.runtime.clock.now_ms(),
        )
        .await;
    Ok(TeamShutdownOutcome::Cancelled)
}
