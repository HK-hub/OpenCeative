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
use super::state::{lock_shutdown_waiters, lock_workers, worker_is_alive};
use super::types::{TEAM_LEAD_NAME, TeamMember, TeamMemberStatus, TeamMessageKind};
use super::validation::validate_optional_text;

/// 处理 lead 的协作式关闭请求，阻塞等待 teammate 响应或宽限超时。
pub(super) async fn request_shutdown(
    manager: &DefaultTeamManager,
    request: TeamShutdownRequest,
    cancel: &mut watch::Receiver<bool>,
) -> Result<TeamShutdownOutcome, TeamError> {
    if !manager.runtime.settings.team.enabled {
        return Err(TeamError::Disabled);
    }
    let team_id = require_lead_team(manager, &request.lead_session_id).await?;
    let member = require_active_member(manager, &team_id, &request.target_name).await?;
    let reason = validate_optional_text(
        request.reason,
        manager.runtime.settings.team.max_message_chars,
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
    let grace_ms = manager.runtime.settings.team.shutdown_grace_ms;
    let outcome = wait_shutdown(manager, &row, &mut rx, cancel, grace_ms).await;
    clear_shutdown_waiter(manager, &row.id);
    outcome
}

/// teammate 响应关闭请求：批准后优雅退出，拒绝必须带原因并继续工作。
pub(super) async fn respond_shutdown(
    manager: &DefaultTeamManager,
    request: TeamShutdownResponseRequest,
) -> Result<TeamShutdownOutcome, TeamError> {
    if !manager.runtime.settings.team.enabled {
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
        expires_at_ms: Some(now.saturating_add(manager.runtime.settings.team.shutdown_grace_ms)),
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

fn clear_shutdown_waiter(manager: &DefaultTeamManager, request_id: &str) {
    lock_shutdown_waiters(&manager.shutdown_waiters).remove(request_id);
}

/// 无活跃等待者说明请求来自已失效的进程内上下文，按 fail closed 终止该请求。
async fn ensure_waiter_active(
    manager: &DefaultTeamManager,
    row: &TeamRequest,
) -> Result<(), TeamError> {
    let waiting = {
        let waiters = lock_shutdown_waiters(&manager.shutdown_waiters);
        waiters.contains_key(&row.id)
    };
    if waiting {
        return Ok(());
    }
    let _ = manager
        .runtime
        .repositories
        .team_requests
        .resolve_request(
            &row.id,
            TeamRequestStatus::Cancelled,
            Some("发起方已不再等待".to_owned()),
            manager.runtime.clock.now_ms(),
        )
        .await;
    Err(TeamError::RequestNotPending(row.id.clone()))
}

fn notify_shutdown_waiter(
    manager: &DefaultTeamManager,
    request_id: &str,
    outcome: TeamShutdownOutcome,
) {
    if let Some(tx) = lock_shutdown_waiters(&manager.shutdown_waiters).remove(request_id) {
        drop(tx.send(outcome));
    }
}

async fn load_shutdown_row(
    manager: &DefaultTeamManager,
    request_id: &str,
    team_id: &str,
    session_id: &str,
) -> Result<TeamRequest, TeamError> {
    if request_id.trim().is_empty() {
        return Err(TeamError::InvalidRequest("request_id 不能为空".to_owned()));
    }
    let row = manager
        .runtime
        .repositories
        .team_requests
        .get_request(request_id.trim())
        .await?
        .ok_or_else(|| TeamError::RequestNotFound(request_id.to_owned()))?;
    if row.kind != TeamRequestKind::Shutdown
        || row.team_id != team_id
        || row.target_session_id != session_id
    {
        return Err(TeamError::InvalidRequest(
            "关闭请求与当前成员不匹配".to_owned(),
        ));
    }
    ensure_pending(&row)?;
    Ok(row)
}

fn ensure_pending(row: &TeamRequest) -> Result<(), TeamError> {
    match row.status {
        TeamRequestStatus::Pending => Ok(()),
        TeamRequestStatus::Expired => Err(TeamError::RequestExpired(row.id.clone())),
        _ => Err(TeamError::RequestNotPending(row.id.clone())),
    }
}

async fn resolve_shutdown_approved(
    manager: &DefaultTeamManager,
    row: &TeamRequest,
) -> Result<TeamShutdownOutcome, TeamError> {
    let now = manager.runtime.clock.now_ms();
    let result = manager
        .runtime
        .repositories
        .team_requests
        .resolve_request(&row.id, TeamRequestStatus::Approved, None, now)
        .await?;
    match result {
        TeamRequestResolution::Resolved(_) => {
            mark_graceful_exit(manager, &row.target_session_id);
            Ok(TeamShutdownOutcome::Approved)
        }
        TeamRequestResolution::Expired(_) => Err(TeamError::RequestExpired(row.id.clone())),
        TeamRequestResolution::NotFound => Err(TeamError::RequestNotFound(row.id.clone())),
        TeamRequestResolution::AlreadyResolved(_) => {
            Err(TeamError::RequestNotPending(row.id.clone()))
        }
    }
}

async fn resolve_shutdown_rejected(
    manager: &DefaultTeamManager,
    row: &TeamRequest,
    reason: Option<String>,
) -> Result<TeamShutdownOutcome, TeamError> {
    let Some(reason) = validate_optional_text(
        reason,
        manager.runtime.settings.team.max_message_chars,
        "拒绝原因 reason ",
    )?
    else {
        return Err(TeamError::InvalidRequest(
            "拒绝关闭请求时必须提供原因".to_owned(),
        ));
    };
    let now = manager.runtime.clock.now_ms();
    let result = manager
        .runtime
        .repositories
        .team_requests
        .resolve_request(
            &row.id,
            TeamRequestStatus::Rejected,
            Some(reason.clone()),
            now,
        )
        .await?;
    match result {
        TeamRequestResolution::Resolved(_) => Ok(TeamShutdownOutcome::Rejected { reason }),
        TeamRequestResolution::Expired(_) => Err(TeamError::RequestExpired(row.id.clone())),
        TeamRequestResolution::NotFound => Err(TeamError::RequestNotFound(row.id.clone())),
        TeamRequestResolution::AlreadyResolved(_) => {
            Err(TeamError::RequestNotPending(row.id.clone()))
        }
    }
}

fn outcome_from_row(row: &TeamRequest) -> TeamShutdownOutcome {
    match row.status {
        TeamRequestStatus::Approved => TeamShutdownOutcome::Approved,
        TeamRequestStatus::Rejected => TeamShutdownOutcome::Rejected {
            reason: row
                .resolution
                .clone()
                .unwrap_or_else(|| "未说明原因".to_owned()),
        },
        TeamRequestStatus::Cancelled => TeamShutdownOutcome::Cancelled,
        _ => TeamShutdownOutcome::Expired,
    }
}

fn mark_graceful_exit(manager: &DefaultTeamManager, session_id: &str) {
    if let Some(handle) = lock_workers(&manager.workers).get(session_id) {
        handle.graceful_tx.send_replace(true);
        handle.wake.notify_one();
    }
}

async fn force_stop_member(manager: &DefaultTeamManager, session_id: &str, now_ms: u64) {
    if let Some(handle) = lock_workers(&manager.workers).get(session_id) {
        handle.cancel_tx.send_replace(true);
        handle.wake.notify_one();
    }
    manager.runtime.turns.cancel(session_id);
    let _ = manager
        .runtime
        .repositories
        .team
        .update_member_status(session_id, TeamMemberStatus::Cancelled, now_ms)
        .await;
}
