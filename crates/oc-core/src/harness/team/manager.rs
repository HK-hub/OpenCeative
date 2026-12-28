//! 默认团队管理器：成员创建、消息路由、邮箱消费、roster 与 worker 关闭。

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use oc_protocol::Session;
use tokio::sync::{Notify, watch};

use super::delivery;
use super::error::TeamError;
use super::message;
use super::ports::{TeamFuture, TeamManager};
use super::recipients::{Recipient, resolve_recipients};
use super::runtime::TeamRuntime;
use super::state::{WorkerHandle, WorkerMap, lock_workers};
use super::types::{
    MAX_TEAM_INBOX_BATCH, TEAM_LEAD_NAME, Team, TeamDraft, TeamMember, TeamMemberDraft,
    TeamMemberInsert, TeamMemberStatus, TeamMembership, TeamMessage, TeamMessageDraft,
    TeamMessageKind, TeamRoster, TeamSendReceipt, TeamSendRequest, TeamSpawnRequest,
};
use super::validation::{
    PreparedSpawn, derive_team_name, validate_message_content, validate_spawn,
};
use super::worker::{TeammateWorkerContext, run_teammate};

const TEAMMATE_TITLE_PREFIX: &str = "队友：";

/// 默认团队管理器：SQLite 团队/邮箱 + 进程内 teammate worker。
pub struct DefaultTeamManager {
    runtime: TeamRuntime,
    workers: WorkerMap,
    spawn_lock: tokio::sync::Mutex<()>,
}

impl DefaultTeamManager {
    /// 使用已装配的团队运行时创建管理器。
    pub fn new(runtime: TeamRuntime) -> Self {
        Self {
            runtime,
            workers: Arc::new(Mutex::new(BTreeMap::new())),
            spawn_lock: tokio::sync::Mutex::new(()),
        }
    }

    async fn require_membership(&self, session_id: &str) -> Result<TeamMembership, TeamError> {
        self.runtime
            .repositories
            .team
            .find_membership(session_id)
            .await?
            .ok_or(TeamError::NoTeam)
    }

    fn notify_worker(&self, session_id: &str) {
        if let Some(handle) = lock_workers(&self.workers).get(session_id) {
            handle.wake.notify_one();
        }
    }

    async fn ensure_team_for_spawn(&self, prepared: &PreparedSpawn) -> Result<Team, TeamError> {
        let lead = self.load_lead_session(&prepared.lead_session_id).await?;
        self.ensure_lead_can_own_team(&lead).await?;
        let team = self.ensure_team_row(&lead).await?;
        self.ensure_member_slot(&team.lead_session_id, &prepared.name)
            .await?;
        Ok(team)
    }

    async fn load_lead_session(&self, session_id: &str) -> Result<Session, TeamError> {
        let lead = self
            .runtime
            .repositories
            .sessions
            .get_session(session_id)
            .await?
            .ok_or_else(|| TeamError::SessionNotFound(session_id.to_owned()))?;
        if lead.parent_session_id.is_some() || lead.delegation_depth > 0 {
            return Err(TeamError::RootSessionRequired(session_id.to_owned()));
        }
        Ok(lead)
    }

    async fn ensure_lead_can_own_team(&self, lead: &Session) -> Result<(), TeamError> {
        if let Some(membership) = self
            .runtime
            .repositories
            .team
            .find_membership(&lead.id)
            .await?
            && membership.member.is_some()
        {
            return Err(TeamError::LeadRequired(lead.id.clone()));
        }
        Ok(())
    }

    async fn ensure_team_row(&self, lead: &Session) -> Result<Team, TeamError> {
        let now = self.runtime.clock.now_ms();
        let team = self
            .runtime
            .repositories
            .team
            .ensure_team(TeamDraft {
                lead_session_id: lead.id.clone(),
                project_id: lead.project_id.clone(),
                name: derive_team_name(&lead.title),
                created_at_ms: now,
            })
            .await?;
        Ok(team)
    }

    async fn ensure_member_slot(&self, team_id: &str, name: &str) -> Result<(), TeamError> {
        let members = self.runtime.repositories.team.list_members(team_id).await?;
        if members.len() >= self.runtime.settings.team.max_members {
            return Err(TeamError::MemberLimit(
                self.runtime.settings.team.max_members,
            ));
        }
        if members.iter().any(|member| member.name == name) {
            return Err(TeamError::NameTaken(name.to_owned()));
        }
        Ok(())
    }

    async fn register_teammate(
        &self,
        team_id: &str,
        prepared: &PreparedSpawn,
    ) -> Result<TeamMember, TeamError> {
        let child = self
            .runtime
            .repositories
            .sessions
            .create_subagent_session(team_id, format!("{TEAMMATE_TITLE_PREFIX}{}", prepared.name))
            .await?;
        let draft = TeamMemberDraft {
            session_id: child.id,
            team_id: team_id.to_owned(),
            name: prepared.name.clone(),
            role: prepared.role.clone(),
            status: TeamMemberStatus::Running,
            created_at_ms: self.runtime.clock.now_ms(),
        };
        match self
            .runtime
            .repositories
            .team
            .create_member(draft, self.runtime.settings.team.max_members)
            .await?
        {
            TeamMemberInsert::Created(member) => Ok(member),
            TeamMemberInsert::LimitReached(limit) => Err(TeamError::MemberLimit(limit)),
            TeamMemberInsert::NameTaken(name) => Err(TeamError::NameTaken(name)),
        }
    }

    fn start_worker(&self, team_id: &str, member: &TeamMember, prompt: &str) {
        let (cancel_tx, cancel_rx) = watch::channel(false);
        let wake = Arc::new(Notify::new());
        {
            let mut workers = lock_workers(&self.workers);
            workers.insert(
                member.session_id.clone(),
                WorkerHandle {
                    team_id: team_id.to_owned(),
                    cancel_tx,
                    wake: Arc::clone(&wake),
                },
            );
        }
        let context = TeammateWorkerContext {
            runtime: self.runtime.clone(),
            team_id: team_id.to_owned(),
            session_id: member.session_id.clone(),
            name: member.name.clone(),
            role: member.role.clone(),
            initial_prompt: message::format_initial_prompt(&member.name, &member.role, prompt),
            shutdown_rx: cancel_rx,
            wake,
            workers: Arc::clone(&self.workers),
        };
        // worker 与调用方解耦：spawn 立即返回，后台等待消息/执行 turn。
        drop(tokio::spawn(run_teammate(context)));
    }

    async fn enqueue_and_dispatch(
        &self,
        team_id: &str,
        sender_session_id: &str,
        sender_name: &str,
        recipients: Vec<Recipient>,
        content: String,
    ) -> Result<TeamSendReceipt, TeamError> {
        let now = self.runtime.clock.now_ms();
        let drafts: Vec<TeamMessageDraft> = recipients
            .iter()
            .map(|recipient| TeamMessageDraft {
                team_id: team_id.to_owned(),
                sender_session_id: sender_session_id.to_owned(),
                sender_name: sender_name.to_owned(),
                recipient_session_id: recipient.session_id.clone(),
                recipient_name: recipient.name.clone(),
                kind: TeamMessageKind::Message,
                content: content.clone(),
                created_at_ms: now,
            })
            .collect();
        self.runtime
            .repositories
            .team
            .enqueue_messages(drafts)
            .await?;
        for recipient in &recipients {
            if recipient.is_lead {
                delivery::spawn_lead_delivery(self.runtime.clone(), team_id.to_owned());
            } else {
                self.notify_worker(&recipient.session_id);
            }
        }
        Ok(TeamSendReceipt {
            recipients: recipients
                .into_iter()
                .map(|recipient| recipient.name)
                .collect(),
        })
    }
}

impl TeamManager for DefaultTeamManager {
    fn spawn(&self, request: TeamSpawnRequest) -> TeamFuture<'_, Result<TeamMember, TeamError>> {
        Box::pin(async move {
            if !self.runtime.settings.team.enabled {
                return Err(TeamError::Disabled);
            }
            let prepared = validate_spawn(request)?;
            let _spawn_guard = self.spawn_lock.lock().await;
            let team = self.ensure_team_for_spawn(&prepared).await?;
            let member = self
                .register_teammate(&team.lead_session_id, &prepared)
                .await?;
            self.start_worker(&team.lead_session_id, &member, &prepared.prompt);
            Ok(member)
        })
    }

    fn send_message(
        &self,
        request: TeamSendRequest,
    ) -> TeamFuture<'_, Result<TeamSendReceipt, TeamError>> {
        Box::pin(async move {
            if !self.runtime.settings.team.enabled {
                return Err(TeamError::Disabled);
            }
            let content = validate_message_content(
                &request.content,
                self.runtime.settings.team.max_message_chars,
            )?;
            let to = request.to.trim();
            if to.is_empty() {
                return Err(TeamError::InvalidRequest("收件人 to 不能为空".to_owned()));
            }
            let membership = self.require_membership(&request.sender_session_id).await?;
            let sender_name = membership
                .member
                .as_ref()
                .map_or_else(|| TEAM_LEAD_NAME.to_owned(), |member| member.name.clone());
            let recipients =
                resolve_recipients(&self.runtime, &self.workers, &membership, to).await?;
            if recipients.is_empty() {
                return Err(TeamError::InvalidRequest(
                    "团队中没有可接收消息的其他成员".to_owned(),
                ));
            }
            let team_id = membership.team.lead_session_id.clone();
            self.enqueue_and_dispatch(
                &team_id,
                &request.sender_session_id,
                &sender_name,
                recipients,
                content,
            )
            .await
        })
    }

    fn check_inbox(&self, session_id: &str) -> TeamFuture<'_, Result<Vec<TeamMessage>, TeamError>> {
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let _ = self.require_membership(&session_id).await?;
            let now = self.runtime.clock.now_ms();
            Ok(self
                .runtime
                .repositories
                .team
                .claim_pending_messages(&session_id, MAX_TEAM_INBOX_BATCH, now)
                .await?)
        })
    }

    fn roster(&self, session_id: &str) -> TeamFuture<'_, Result<TeamRoster, TeamError>> {
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let membership = self.require_membership(&session_id).await?;
            let members = self
                .runtime
                .repositories
                .team
                .list_members(&membership.team.lead_session_id)
                .await?;
            Ok(TeamRoster {
                team: membership.team,
                members,
            })
        })
    }

    fn shutdown_team(&self, lead_session_id: &str) -> TeamFuture<'_, Result<u64, TeamError>> {
        let lead_session_id = lead_session_id.to_owned();
        Box::pin(async move {
            if self
                .runtime
                .repositories
                .team
                .get_team(&lead_session_id)
                .await?
                .is_none()
            {
                return Ok(0);
            }
            let mut targets = Vec::new();
            {
                let workers = lock_workers(&self.workers);
                for (session_id, handle) in workers.iter() {
                    if handle.team_id != lead_session_id {
                        continue;
                    }
                    handle.cancel_tx.send_replace(true);
                    handle.wake.notify_one();
                    targets.push(session_id.clone());
                }
            }
            for session_id in &targets {
                self.runtime.turns.cancel(session_id);
            }
            Ok(u64::try_from(targets.len()).unwrap_or(u64::MAX))
        })
    }
}
