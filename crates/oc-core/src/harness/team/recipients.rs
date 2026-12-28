//! 团队消息收件人解析：lead 别名、直接成员与 `*` 广播。

use super::error::TeamError;
use super::runtime::TeamRuntime;
use super::state::{WorkerMap, lock_workers};
use super::types::{TEAM_BROADCAST_TARGET, TEAM_LEAD_NAME, TeamMembership, is_lead_target};

/// 解析后的消息收件人。
pub(super) struct Recipient {
    pub(super) session_id: String,
    pub(super) name: String,
    pub(super) is_lead: bool,
}

/// 解析发送目标：`*` 广播、lead 别名或团队内唯一成员名。
pub(super) async fn resolve_recipients(
    runtime: &TeamRuntime,
    workers: &WorkerMap,
    membership: &TeamMembership,
    to: &str,
) -> Result<Vec<Recipient>, TeamError> {
    let team_id = &membership.team.lead_session_id;
    let sender_session_id = membership
        .member
        .as_ref()
        .map_or_else(|| team_id.clone(), |member| member.session_id.clone());
    if to == TEAM_BROADCAST_TARGET {
        return broadcast_recipients(runtime, workers, membership, &sender_session_id).await;
    }
    if is_lead_target(to) {
        if membership.member.is_none() {
            return Err(TeamError::CannotMessageSelf);
        }
        return Ok(vec![lead_recipient(team_id)]);
    }
    direct_recipient(runtime, workers, membership, to, &sender_session_id)
        .await
        .map(|recipient| vec![recipient])
}

fn lead_recipient(team_id: &str) -> Recipient {
    Recipient {
        session_id: team_id.to_owned(),
        name: TEAM_LEAD_NAME.to_owned(),
        is_lead: true,
    }
}

fn worker_alive(workers: &WorkerMap, session_id: &str) -> bool {
    lock_workers(workers).contains_key(session_id)
}

async fn broadcast_recipients(
    runtime: &TeamRuntime,
    workers: &WorkerMap,
    membership: &TeamMembership,
    sender_session_id: &str,
) -> Result<Vec<Recipient>, TeamError> {
    let team_id = &membership.team.lead_session_id;
    let mut recipients = Vec::new();
    if membership.member.is_some() {
        recipients.push(lead_recipient(team_id));
    }
    for member in runtime.repositories.team.list_members(team_id).await? {
        if member.session_id == sender_session_id
            || !member.status.is_active()
            || !worker_alive(workers, &member.session_id)
        {
            continue;
        }
        recipients.push(Recipient {
            session_id: member.session_id,
            name: member.name,
            is_lead: false,
        });
    }
    Ok(recipients)
}

async fn direct_recipient(
    runtime: &TeamRuntime,
    workers: &WorkerMap,
    membership: &TeamMembership,
    to: &str,
    sender_session_id: &str,
) -> Result<Recipient, TeamError> {
    let team_id = &membership.team.lead_session_id;
    let member = runtime
        .repositories
        .team
        .get_member_by_name(team_id, to)
        .await?
        .ok_or_else(|| TeamError::UnknownRecipient(to.to_owned()))?;
    if member.session_id == sender_session_id {
        return Err(TeamError::CannotMessageSelf);
    }
    if !member.status.is_active() || !worker_alive(workers, &member.session_id) {
        return Err(TeamError::MemberNotActive(member.name));
    }
    Ok(Recipient {
        session_id: member.session_id,
        name: member.name,
        is_lead: false,
    })
}
