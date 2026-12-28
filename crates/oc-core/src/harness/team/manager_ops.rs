//! 默认团队管理器的创建与成员注册辅助。

use std::sync::Arc;

use oc_protocol::Session;
use tokio::sync::{Notify, watch};

use super::error::TeamError;
use super::manager::DefaultTeamManager;
use super::message;
use super::state::{WorkerHandle, lock_workers};
use super::types::{
    Team, TeamDraft, TeamMember, TeamMemberDraft, TeamMemberInsert, TeamMemberStatus,
};
use super::validation::{PreparedSpawn, derive_team_name};
use super::worker::{TeammateWorkerContext, run_teammate};

const TEAMMATE_TITLE_PREFIX: &str = "队友：";

impl DefaultTeamManager {
    pub(super) async fn ensure_team_for_spawn(
        &self,
        prepared: &PreparedSpawn,
    ) -> Result<Team, TeamError> {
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
        self.runtime
            .repositories
            .team
            .ensure_team(TeamDraft {
                lead_session_id: lead.id.clone(),
                project_id: lead.project_id.clone(),
                name: derive_team_name(&lead.title),
                created_at_ms: now,
            })
            .await
            .map_err(TeamError::from)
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

    pub(super) async fn register_teammate(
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

    pub(super) fn start_worker(&self, team_id: &str, member: &TeamMember, prompt: &str) {
        let (cancel_tx, cancel_rx) = watch::channel(false);
        let (graceful_tx, graceful_rx) = watch::channel(false);
        let wake = Arc::new(Notify::new());
        {
            let mut workers = lock_workers(&self.workers);
            workers.insert(
                member.session_id.clone(),
                WorkerHandle {
                    team_id: team_id.to_owned(),
                    cancel_tx,
                    graceful_tx,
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
            graceful_rx,
            wake,
            workers: Arc::clone(&self.workers),
        };
        // worker 与调用方解耦：spawn 立即返回，后台等待消息/执行 turn。
        drop(tokio::spawn(run_teammate(context)));
    }
}
