//! SQLite 会话目标仓储：事务内写目标行并追加 `GoalUpdated`/`GoalCleared` 事件。

use oc_protocol::{EventKind, SessionGoal};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, TransactionTrait,
};
use serde_json::json;

use crate::constants::{event_payload, goal_action};
use crate::domain::error::StoreError;
use crate::domain::repositories::{GoalRepository, RepoFuture};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::helpers::{append_event_in_connection, ensure_session_exists, now_ms};

/// SQLite 会话目标仓储实现。
#[derive(Clone)]
pub struct SqliteGoalRepository {
    db: SqliteConn,
}

impl SqliteGoalRepository {
    /// 使用共享数据库连接创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl GoalRepository for SqliteGoalRepository {
    fn get(&self, session_id: &str) -> RepoFuture<'_, Result<Option<SessionGoal>, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let Some(model) = entities::session_goal::Entity::find_by_id(&session_id)
                .one(&db)
                .await?
            else {
                return Ok(None);
            };
            Ok(Some(mappers::goal_from_model(model)?))
        })
    }

    fn put(
        &self,
        session_id: &str,
        goal: SessionGoal,
        action: &str,
    ) -> RepoFuture<'_, Result<SessionGoal, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        let action = action.to_owned();
        Box::pin(async move {
            let tx = db.begin().await?;
            ensure_session_exists(&tx, &session_id).await?;
            entities::session_goal::Entity::delete_many()
                .filter(entities::session_goal::Column::SessionId.eq(&session_id))
                .exec(&tx)
                .await?;
            mappers::goal_to_model(&session_id, &goal)
                .insert(&tx)
                .await?;
            append_goal_updated(&tx, &session_id, &goal, &action).await?;
            tx.commit().await?;
            Ok(goal)
        })
    }

    fn update(
        &self,
        session_id: &str,
        expected_revision: u64,
        goal: SessionGoal,
    ) -> RepoFuture<'_, Result<SessionGoal, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let tx = db.begin().await?;
            ensure_session_exists(&tx, &session_id).await?;
            let existing = entities::session_goal::Entity::find_by_id(&session_id)
                .one(&tx)
                .await?
                .ok_or_else(|| StoreError::NotFound(format!("目标不存在：{session_id}")))?;
            if mappers::to_u64(existing.revision) != expected_revision {
                return Err(StoreError::NotFound(format!(
                    "目标版本冲突：期望 {expected_revision}"
                )));
            }
            let model = mappers::goal_to_model(&session_id, &goal);
            model.update(&tx).await?;
            append_goal_updated(&tx, &session_id, &goal, goal_action::UPDATED).await?;
            tx.commit().await?;
            Ok(goal)
        })
    }

    fn clear(&self, session_id: &str) -> RepoFuture<'_, Result<bool, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let tx = db.begin().await?;
            ensure_session_exists(&tx, &session_id).await?;
            let Some(existing) = entities::session_goal::Entity::find_by_id(&session_id)
                .one(&tx)
                .await?
            else {
                tx.commit().await?;
                return Ok(false);
            };
            entities::session_goal::Entity::delete_many()
                .filter(entities::session_goal::Column::SessionId.eq(&session_id))
                .exec(&tx)
                .await?;
            let payload = json!({
                event_payload::GOAL_ACTION: goal_action::CLEARED,
                event_payload::GOAL_ID: existing.goal_id,
            });
            append_event_in_connection(&tx, &session_id, EventKind::GoalCleared, payload, now_ms())
                .await?;
            tx.commit().await?;
            Ok(true)
        })
    }
}

async fn append_goal_updated<C: ConnectionTrait>(
    connection: &C,
    session_id: &str,
    goal: &SessionGoal,
    action: &str,
) -> Result<(), StoreError> {
    let payload = json!({
        event_payload::GOAL_ACTION: action,
        event_payload::GOAL: goal,
    });
    append_event_in_connection(
        connection,
        session_id,
        EventKind::GoalUpdated,
        payload,
        now_ms(),
    )
    .await
    .map(|_| ())
}
