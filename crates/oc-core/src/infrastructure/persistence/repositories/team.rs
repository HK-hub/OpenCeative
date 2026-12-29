//! SQLite Agent Teams 仓储：团队/成员注册、身份解析、邮箱入队与原子领取。

use sea_orm::sea_query::Expr;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseTransaction, EntityTrait, PaginatorTrait, QueryFilter,
    QueryOrder, QuerySelect, TransactionTrait,
};

use crate::domain::error::StoreError;
use crate::domain::repositories::{RepoFuture, TeamRepository};
use crate::harness::team::{
    Team, TeamDraft, TeamMember, TeamMemberDraft, TeamMemberInsert, TeamMemberStatus,
    TeamMembership, TeamMessage, TeamMessageDraft,
};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::helpers::{new_id, rowid};

/// SQLite 团队仓储实现。
#[derive(Clone)]
pub struct SqliteTeamRepository {
    db: SqliteConn,
}

impl SqliteTeamRepository {
    /// 使用共享数据库连接创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl TeamRepository for SqliteTeamRepository {
    fn ensure_team(&self, draft: TeamDraft) -> RepoFuture<'_, Result<Team, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let tx = db.begin().await?;
            let session = entities::session::Entity::find_by_id(&draft.lead_session_id)
                .one(&tx)
                .await?
                .ok_or_else(|| StoreError::SessionNotFound(draft.lead_session_id.clone()))?;
            if session.project_id != draft.project_id {
                return Err(StoreError::InvalidData(
                    "团队所属项目与会话项目不一致".to_owned(),
                ));
            }
            if let Some(existing) = entities::team::Entity::find_by_id(&draft.lead_session_id)
                .one(&tx)
                .await?
            {
                tx.commit().await?;
                return Ok(mappers::team_to_domain(existing));
            }
            let team = Team {
                lead_session_id: draft.lead_session_id,
                name: draft.name,
                created_at_ms: draft.created_at_ms,
                updated_at_ms: draft.created_at_ms,
            };
            mappers::team_to_model(&team, &draft.project_id)
                .insert(&tx)
                .await?;
            tx.commit().await?;
            Ok(team)
        })
    }

    fn get_team(&self, lead_session_id: &str) -> RepoFuture<'_, Result<Option<Team>, StoreError>> {
        let db = self.db.clone();
        let lead_session_id = lead_session_id.to_owned();
        Box::pin(async move {
            Ok(entities::team::Entity::find_by_id(lead_session_id)
                .one(&db)
                .await?
                .map(mappers::team_to_domain))
        })
    }

    fn find_membership(
        &self,
        session_id: &str,
    ) -> RepoFuture<'_, Result<Option<TeamMembership>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let member = entities::team_member::Entity::find_by_id(&session_id)
                .one(&db)
                .await?
                .map(mappers::team_member_to_domain)
                .transpose()?;
            if let Some(member) = member {
                let team = entities::team::Entity::find_by_id(&member.team_id)
                    .one(&db)
                    .await?
                    .ok_or_else(|| {
                        StoreError::InvalidData(format!("成员所属团队不存在：{}", member.team_id))
                    })?;
                return Ok(Some(TeamMembership {
                    team: mappers::team_to_domain(team),
                    member: Some(member),
                }));
            }
            let team = entities::team::Entity::find_by_id(&session_id)
                .one(&db)
                .await?;
            Ok(team.map(|team| TeamMembership {
                team: mappers::team_to_domain(team),
                member: None,
            }))
        })
    }

    fn create_member(
        &self,
        draft: TeamMemberDraft,
        max_members: usize,
    ) -> RepoFuture<'_, Result<TeamMemberInsert, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let tx = db.begin().await?;
            validate_member_session(&tx, &draft).await?;
            let count = entities::team_member::Entity::find()
                .filter(entities::team_member::Column::TeamId.eq(&draft.team_id))
                .count(&tx)
                .await?;
            let max_members = u64::try_from(max_members).unwrap_or(u64::MAX);
            if count >= max_members {
                tx.commit().await?;
                return Ok(TeamMemberInsert::LimitReached(
                    usize::try_from(max_members).unwrap_or(usize::MAX),
                ));
            }
            let exists = entities::team_member::Entity::find()
                .filter(entities::team_member::Column::TeamId.eq(&draft.team_id))
                .filter(entities::team_member::Column::Name.eq(&draft.name))
                .one(&tx)
                .await?
                .is_some();
            if exists {
                tx.commit().await?;
                return Ok(TeamMemberInsert::NameTaken(draft.name));
            }
            let member = TeamMember {
                session_id: draft.session_id,
                team_id: draft.team_id,
                name: draft.name,
                role: draft.role,
                status: draft.status,
                created_at_ms: draft.created_at_ms,
                updated_at_ms: draft.created_at_ms,
            };
            mappers::team_member_to_model(&member).insert(&tx).await?;
            tx.commit().await?;
            Ok(TeamMemberInsert::Created(member))
        })
    }

    fn list_members(&self, team_id: &str) -> RepoFuture<'_, Result<Vec<TeamMember>, StoreError>> {
        let db = self.db.clone();
        let team_id = team_id.to_owned();
        Box::pin(async move {
            let models = entities::team_member::Entity::find()
                .filter(entities::team_member::Column::TeamId.eq(team_id))
                .order_by_asc(entities::team_member::Column::CreatedAtMs)
                .order_by_asc(rowid())
                .all(&db)
                .await?;
            models
                .into_iter()
                .map(mappers::team_member_to_domain)
                .collect()
        })
    }

    fn get_member_by_name(
        &self,
        team_id: &str,
        name: &str,
    ) -> RepoFuture<'_, Result<Option<TeamMember>, StoreError>> {
        let db = self.db.clone();
        let team_id = team_id.to_owned();
        let name = name.to_owned();
        Box::pin(async move {
            entities::team_member::Entity::find()
                .filter(entities::team_member::Column::TeamId.eq(team_id))
                .filter(entities::team_member::Column::Name.eq(name))
                .one(&db)
                .await?
                .map(mappers::team_member_to_domain)
                .transpose()
        })
    }

    fn update_member_status(
        &self,
        session_id: &str,
        status: TeamMemberStatus,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<bool, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let result = entities::team_member::Entity::update_many()
                .col_expr(
                    entities::team_member::Column::Status,
                    Expr::value(status.as_str()),
                )
                .col_expr(
                    entities::team_member::Column::UpdatedAtMs,
                    Expr::value(mappers::to_i64(now_ms)),
                )
                .filter(entities::team_member::Column::SessionId.eq(session_id))
                .exec(&db)
                .await?;
            Ok(result.rows_affected > 0)
        })
    }

    fn enqueue_messages(
        &self,
        drafts: Vec<TeamMessageDraft>,
    ) -> RepoFuture<'_, Result<Vec<TeamMessage>, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            if drafts.is_empty() {
                return Ok(Vec::new());
            }
            let tx = db.begin().await?;
            let mut messages = Vec::with_capacity(drafts.len());
            for draft in drafts {
                let message = TeamMessage {
                    id: new_id(),
                    team_id: draft.team_id,
                    sender_session_id: draft.sender_session_id,
                    sender_name: draft.sender_name,
                    recipient_session_id: draft.recipient_session_id,
                    recipient_name: draft.recipient_name,
                    kind: draft.kind,
                    priority: draft.priority,
                    content: draft.content,
                    created_at_ms: draft.created_at_ms,
                    delivered_at_ms: None,
                };
                mappers::team_message_to_model(&message).insert(&tx).await?;
                messages.push(message);
            }
            tx.commit().await?;
            Ok(messages)
        })
    }

    fn claim_pending_messages(
        &self,
        recipient_session_id: &str,
        limit: u32,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<Vec<TeamMessage>, StoreError>> {
        let db = self.db.clone();
        let recipient_session_id = recipient_session_id.to_owned();
        Box::pin(async move {
            let tx = db.begin().await?;
            let first = entities::team_message::Entity::find()
                .filter(
                    entities::team_message::Column::RecipientSessionId.eq(&recipient_session_id),
                )
                .filter(entities::team_message::Column::DeliveredAtMs.is_null())
                .order_by_asc(entities::team_message::Column::Priority)
                .order_by_asc(entities::team_message::Column::CreatedAtMs)
                .order_by_asc(rowid())
                .one(&tx)
                .await?;
            let Some(first) = first else {
                tx.commit().await?;
                return Ok(Vec::new());
            };
            let models = entities::team_message::Entity::find()
                .filter(
                    entities::team_message::Column::RecipientSessionId.eq(&recipient_session_id),
                )
                .filter(entities::team_message::Column::DeliveredAtMs.is_null())
                .filter(entities::team_message::Column::Priority.eq(first.priority))
                .order_by_asc(entities::team_message::Column::CreatedAtMs)
                .order_by_asc(rowid())
                .limit(u64::from(limit.max(1)))
                .all(&tx)
                .await?;
            if models.is_empty() {
                tx.commit().await?;
                return Ok(Vec::new());
            }
            let ids: Vec<String> = models.iter().map(|model| model.id.clone()).collect();
            entities::team_message::Entity::update_many()
                .col_expr(
                    entities::team_message::Column::DeliveredAtMs,
                    Expr::value(mappers::to_i64(now_ms)),
                )
                .filter(entities::team_message::Column::Id.is_in(ids))
                .filter(entities::team_message::Column::DeliveredAtMs.is_null())
                .exec(&tx)
                .await?;
            tx.commit().await?;
            models
                .into_iter()
                .map(|model| {
                    let mut message = mappers::team_message_to_domain(model)?;
                    message.delivered_at_ms = Some(now_ms);
                    Ok(message)
                })
                .collect()
        })
    }

    fn list_messages(
        &self,
        team_id: &str,
        limit: u32,
    ) -> RepoFuture<'_, Result<Vec<TeamMessage>, StoreError>> {
        let db = self.db.clone();
        let team_id = team_id.to_owned();
        Box::pin(async move {
            let models = entities::team_message::Entity::find()
                .filter(entities::team_message::Column::TeamId.eq(team_id))
                .order_by_asc(entities::team_message::Column::CreatedAtMs)
                .order_by_asc(rowid())
                .limit(u64::from(limit.max(1)))
                .all(&db)
                .await?;
            models
                .into_iter()
                .map(mappers::team_message_to_domain)
                .collect()
        })
    }
}

async fn validate_member_session(
    tx: &DatabaseTransaction,
    draft: &TeamMemberDraft,
) -> Result<(), StoreError> {
    let team = entities::team::Entity::find_by_id(&draft.team_id)
        .one(tx)
        .await?
        .ok_or_else(|| StoreError::NotFound(format!("团队不存在：{}", draft.team_id)))?;
    let session = entities::session::Entity::find_by_id(&draft.session_id)
        .one(tx)
        .await?
        .ok_or_else(|| StoreError::SessionNotFound(draft.session_id.clone()))?;
    if session.parent_session_id.as_deref() != Some(team.lead_session_id.as_str()) {
        return Err(StoreError::InvalidData(
            "团队成员会话必须挂载在 lead 会话之下".to_owned(),
        ));
    }
    Ok(())
}
