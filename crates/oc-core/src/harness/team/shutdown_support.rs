//! shutdown 握手辅助：等待者登记、请求加载/解析与成员终止操作。

use super::error::TeamError;
use super::manager::DefaultTeamManager;
use super::requests::{
    TeamRequest, TeamRequestKind, TeamRequestResolution, TeamRequestStatus, TeamShutdownOutcome,
};
use super::state::{lock_shutdown_waiters, lock_workers};
use super::types::TeamMemberStatus;
use super::validation::validate_optional_text;

pub(super) fn clear_shutdown_waiter(manager: &DefaultTeamManager, request_id: &str) {
    lock_shutdown_waiters(&manager.shutdown_waiters).remove(request_id);
}

/// 无活跃等待者说明请求来自已失效的进程内上下文，按 fail closed 终止该请求。
pub(super) async fn ensure_waiter_active(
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

pub(super) fn notify_shutdown_waiter(
    manager: &DefaultTeamManager,
    request_id: &str,
    outcome: TeamShutdownOutcome,
) {
    if let Some(tx) = lock_shutdown_waiters(&manager.shutdown_waiters).remove(request_id) {
        drop(tx.send(outcome));
    }
}

pub(super) async fn load_shutdown_row(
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

pub(super) async fn resolve_shutdown_approved(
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

pub(super) async fn resolve_shutdown_rejected(
    manager: &DefaultTeamManager,
    row: &TeamRequest,
    reason: Option<String>,
) -> Result<TeamShutdownOutcome, TeamError> {
    let Some(reason) = validate_optional_text(
        reason,
        manager.runtime.team().max_message_chars,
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

pub(super) fn outcome_from_row(row: &TeamRequest) -> TeamShutdownOutcome {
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

pub(super) async fn force_stop_member(manager: &DefaultTeamManager, session_id: &str, now_ms: u64) {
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
