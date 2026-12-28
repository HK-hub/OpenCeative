//! 默认团队管理器：成员创建、消息路由、邮箱消费、roster 与 worker 关闭。

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use tokio::sync::watch;

use super::delivery;
use super::error::TeamError;
use super::ports::{TeamFuture, TeamManager};
use super::recipients::{Recipient, resolve_recipients};
use super::runtime::TeamRuntime;
use super::state::{PlanWaiterMap, ShutdownWaiterMap, WorkerMap, lock_workers};
use super::types::{
    MAX_TEAM_INBOX_BATCH, TEAM_LEAD_NAME, TeamMember, TeamMembership, TeamMessage,
    TeamMessageDraft, TeamMessageKind, TeamMessagePriority, TeamRoster, TeamSendReceipt,
    TeamSendRequest, TeamSpawnRequest,
};
use super::validation::{validate_message_content, validate_spawn};

/// 默认团队管理器：SQLite 团队/邮箱 + 进程内 teammate worker。
pub struct DefaultTeamManager {
    pub(super) runtime: TeamRuntime,
    pub(super) workers: WorkerMap,
    pub(super) spawn_lock: tokio::sync::Mutex<()>,
    pub(super) shutdown_waiters: ShutdownWaiterMap,
    pub(super) plan_waiters: PlanWaiterMap,
}

/// 控制消息入队参数（shutdown/plan approval 请求等）。
pub(super) struct ControlMessage<'a> {
    pub(super) team_id: &'a str,
    pub(super) sender_session_id: &'a str,
    pub(super) sender_name: &'a str,
    pub(super) recipient_session_id: &'a str,
    pub(super) recipient_name: &'a str,
    pub(super) kind: TeamMessageKind,
    pub(super) content: String,
}

impl DefaultTeamManager {
    /// 使用已装配的团队运行时创建管理器。
    pub fn new(runtime: TeamRuntime) -> Self {
        Self {
            runtime,
            workers: Arc::new(Mutex::new(BTreeMap::new())),
            spawn_lock: tokio::sync::Mutex::new(()),
            shutdown_waiters: Arc::new(Mutex::new(BTreeMap::new())),
            plan_waiters: Arc::new(Mutex::new(BTreeMap::new())),
        }
    }

    pub(super) async fn require_membership(
        &self,
        session_id: &str,
    ) -> Result<TeamMembership, TeamError> {
        self.runtime
            .repositories
            .team
            .find_membership(session_id)
            .await?
            .ok_or(TeamError::NoTeam)
    }

    pub(super) fn notify_worker(&self, session_id: &str) {
        if let Some(handle) = lock_workers(&self.workers).get(session_id) {
            handle.wake.notify_one();
        }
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
        let sender_is_lead = sender_session_id == team_id;
        let priority = TeamMessagePriority::for_message(TeamMessageKind::Message, sender_is_lead);
        let drafts: Vec<TeamMessageDraft> = recipients
            .iter()
            .map(|recipient| TeamMessageDraft {
                team_id: team_id.to_owned(),
                sender_session_id: sender_session_id.to_owned(),
                sender_name: sender_name.to_owned(),
                recipient_session_id: recipient.session_id.clone(),
                recipient_name: recipient.name.clone(),
                kind: TeamMessageKind::Message,
                priority,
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

    pub(super) async fn enqueue_control(
        &self,
        message: ControlMessage<'_>,
    ) -> Result<TeamMessage, TeamError> {
        let draft = TeamMessageDraft {
            team_id: message.team_id.to_owned(),
            sender_session_id: message.sender_session_id.to_owned(),
            sender_name: message.sender_name.to_owned(),
            recipient_session_id: message.recipient_session_id.to_owned(),
            recipient_name: message.recipient_name.to_owned(),
            kind: message.kind,
            priority: TeamMessagePriority::for_message(message.kind, false),
            content: message.content,
            created_at_ms: self.runtime.clock.now_ms(),
        };
        let mut sent = self
            .runtime
            .repositories
            .team
            .enqueue_messages(vec![draft])
            .await?;
        sent.pop()
            .ok_or_else(|| TeamError::Internal("控制消息未生成".to_owned()))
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

    fn request_shutdown(
        &self,
        request: super::requests::TeamShutdownRequest,
        mut cancel: watch::Receiver<bool>,
    ) -> TeamFuture<'_, Result<super::requests::TeamShutdownOutcome, TeamError>> {
        Box::pin(async move { super::shutdown::request_shutdown(self, request, &mut cancel).await })
    }

    fn respond_shutdown(
        &self,
        request: super::requests::TeamShutdownResponseRequest,
    ) -> TeamFuture<'_, Result<super::requests::TeamShutdownOutcome, TeamError>> {
        Box::pin(async move { super::shutdown::respond_shutdown(self, request).await })
    }

    fn submit_plan(
        &self,
        request: super::requests::TeamPlanSubmitRequest,
        mut cancel: watch::Receiver<bool>,
    ) -> TeamFuture<'_, Result<super::requests::TeamPlanDecision, TeamError>> {
        Box::pin(async move { super::plan::submit_plan(self, request, &mut cancel).await })
    }

    fn resolve_plan(
        &self,
        request: super::requests::TeamPlanResolveRequest,
    ) -> TeamFuture<'_, Result<super::requests::TeamPlanDecision, TeamError>> {
        Box::pin(async move { super::plan::resolve_plan(self, request).await })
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
            let _ = self
                .runtime
                .repositories
                .team_requests
                .cancel_pending_requests(
                    &lead_session_id,
                    "团队已强制关闭",
                    self.runtime.clock.now_ms(),
                )
                .await;
            Ok(u64::try_from(targets.len()).unwrap_or(u64::MAX))
        })
    }
}
