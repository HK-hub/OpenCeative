//! SQLite 团队协议请求仓储：事务化创建、重复 pending 检查与原子状态迁移。

use sea_orm::sea_query::Expr;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseTransaction, EntityTrait, QueryFilter, QueryOrder,
    QuerySelect, TransactionTrait,
};

use crate::domain::error::StoreError;
use crate::domain::repositories::{RepoFuture, TeamRequestRepository};
use crate::harness::team::{
    TeamRequest, TeamRequestDraft, TeamRequestInsert, TeamRequestResolution, TeamRequestStatus,
};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::helpers::{new_id, rowid};

/// SQLite 团队协议请求仓储实现。
#[derive(Clone)]
pub struct SqliteTeamRequestRepository {
    db: SqliteConn,
}

impl SqliteTeamRequestRepository {
    /// 使用共享数据库连接创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl TeamRequestRepository for SqliteTeamRequestRepository {
    fn create_request(
        &self,
        draft: TeamRequestDraft,
    ) -> RepoFuture<'_, Result<TeamRequestInsert, StoreError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let tx = db.begin().await?;
            validate_participants(&tx, &draft).await?;
            let duplicate = entities::team_request::Entity::find()
                .filter(entities::team_request::Column::TeamId.eq(&draft.team_id))
                .filter(entities::team_request::Column::Kind.eq(draft.kind.as_str()))
                .filter(
                    entities::team_request::Column::RequesterSessionId
                        .eq(&draft.requester_session_id),
                )
                .filter(
                    entities::team_request::Column::TargetSessionId.eq(&draft.target_session_id),
                )
                .filter(
                    entities::team_request::Column::Status.eq(TeamRequestStatus::Pending.as_str()),
                )
                .one(&tx)
                .await?;
            if duplicate.is_some() {
                tx.commit().await?;
                return Ok(TeamRequestInsert::DuplicatePending);
            }
            let request = TeamRequest {
                id: new_id(),
                team_id: draft.team_id,
                kind: draft.kind,
                requester_session_id: draft.requester_session_id,
                requester_name: draft.requester_name,
                target_session_id: draft.target_session_id,
                target_name: draft.target_name,
                status: TeamRequestStatus::Pending,
                payload: draft.payload,
                resolution: None,
                created_at_ms: draft.created_at_ms,
                expires_at_ms: draft.expires_at_ms,
                resolved_at_ms: None,
            };
            mappers::team_request_to_model(&request).insert(&tx).await?;
            tx.commit().await?;
            Ok(TeamRequestInsert::Created(Box::new(request)))
        })
    }

    fn get_request(&self, id: &str) -> RepoFuture<'_, Result<Option<TeamRequest>, StoreError>> {
        let db = self.db.clone();
        let id = id.to_owned();
        Box::pin(async move {
            entities::team_request::Entity::find_by_id(id)
                .one(&db)
                .await?
                .map(mappers::team_request_to_domain)
                .transpose()
        })
    }

    fn resolve_request(
        &self,
        id: &str,
        status: TeamRequestStatus,
        resolution: Option<String>,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<TeamRequestResolution, StoreError>> {
        let db = self.db.clone();
        let id = id.to_owned();
        Box::pin(async move {
            if status.is_pending() {
                return Err(StoreError::InvalidData(
                    "解析请求时不能写入 pending 状态".to_owned(),
                ));
            }
            let tx = db.begin().await?;
            let Some(model) = entities::team_request::Entity::find_by_id(&id)
                .one(&tx)
                .await?
            else {
                tx.commit().await?;
                return Ok(TeamRequestResolution::NotFound);
            };
            let mut request = mappers::team_request_to_domain(model)?;
            if !request.status.is_pending() {
                tx.commit().await?;
                return Ok(TeamRequestResolution::AlreadyResolved(request));
            }
            if is_expired(&request, now_ms)
                && matches!(
                    status,
                    TeamRequestStatus::Approved | TeamRequestStatus::Rejected
                )
            {
                request.status = TeamRequestStatus::Expired;
                request.resolution = Some("请求已超过有效期".to_owned());
                request.resolved_at_ms = Some(now_ms);
                update_request(&tx, &request).await?;
                tx.commit().await?;
                return Ok(TeamRequestResolution::Expired(request));
            }
            request.status = status;
            request.resolution = resolution;
            request.resolved_at_ms = Some(now_ms);
            update_request(&tx, &request).await?;
            tx.commit().await?;
            Ok(TeamRequestResolution::Resolved(request))
        })
    }

    fn list_requests(
        &self,
        team_id: &str,
        limit: u32,
    ) -> RepoFuture<'_, Result<Vec<TeamRequest>, StoreError>> {
        let db = self.db.clone();
        let team_id = team_id.to_owned();
        Box::pin(async move {
            let models = entities::team_request::Entity::find()
                .filter(entities::team_request::Column::TeamId.eq(team_id))
                .order_by_asc(entities::team_request::Column::CreatedAtMs)
                .order_by_asc(rowid())
                .limit(u64::from(limit.max(1)))
                .all(&db)
                .await?;
            models
                .into_iter()
                .map(mappers::team_request_to_domain)
                .collect()
        })
    }

    fn cancel_pending_requests(
        &self,
        team_id: &str,
        reason: &str,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<u64, StoreError>> {
        let db = self.db.clone();
        let team_id = team_id.to_owned();
        let reason = reason.to_owned();
        Box::pin(async move {
            let result = entities::team_request::Entity::update_many()
                .col_expr(
                    entities::team_request::Column::Status,
                    Expr::value(TeamRequestStatus::Cancelled.as_str()),
                )
                .col_expr(
                    entities::team_request::Column::Resolution,
                    Expr::value(Some(reason)),
                )
                .col_expr(
                    entities::team_request::Column::ResolvedAtMs,
                    Expr::value(Some(mappers::to_i64(now_ms))),
                )
                .filter(entities::team_request::Column::TeamId.eq(team_id))
                .filter(
                    entities::team_request::Column::Status.eq(TeamRequestStatus::Pending.as_str()),
                )
                .exec(&db)
                .await?;
            Ok(result.rows_affected)
        })
    }
}

async fn validate_participants(
    tx: &DatabaseTransaction,
    draft: &TeamRequestDraft,
) -> Result<(), StoreError> {
    let team = entities::team::Entity::find_by_id(&draft.team_id)
        .one(tx)
        .await?
        .ok_or_else(|| StoreError::NotFound(format!("团队不存在：{}", draft.team_id)))?;
    if draft.requester_session_id == draft.target_session_id {
        return Err(StoreError::InvalidData(
            "请求发起方与目标不能是同一会话".to_owned(),
        ));
    }
    ensure_team_participant(tx, &team.lead_session_id, &draft.requester_session_id).await?;
    ensure_team_participant(tx, &team.lead_session_id, &draft.target_session_id).await
}

async fn ensure_team_participant(
    tx: &DatabaseTransaction,
    team_id: &str,
    session_id: &str,
) -> Result<(), StoreError> {
    if session_id == team_id {
        return Ok(());
    }
    let exists = entities::team_member::Entity::find_by_id(session_id)
        .one(tx)
        .await?
        .is_some_and(|member| member.team_id == team_id);
    if !exists {
        return Err(StoreError::InvalidData(format!(
            "会话不属于该团队：{session_id}"
        )));
    }
    Ok(())
}

fn is_expired(request: &TeamRequest, now_ms: u64) -> bool {
    request
        .expires_at_ms
        .is_some_and(|expires| expires < now_ms)
}

async fn update_request(tx: &DatabaseTransaction, request: &TeamRequest) -> Result<(), StoreError> {
    mappers::team_request_to_model(request).update(tx).await?;
    Ok(())
}
