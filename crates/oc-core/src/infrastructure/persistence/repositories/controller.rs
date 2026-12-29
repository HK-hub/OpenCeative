//! SQLite controller 租约仓储实现。

use oc_protocol::{ControllerClaimResult, ControllerMutationResult, EventKind, SessionController};
use sea_orm::{ActiveModelTrait, ActiveValue, IntoActiveModel, TransactionTrait};
use serde_json::{Value, json};

use crate::constants::event_payload;
use crate::domain::error::StoreError;
use crate::domain::repositories::{ControllerLeaseRepository, RepoFuture};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::helpers::{append_event_in_connection, load_session, now_ms};

/// SQLite controller 租约仓储实现。
#[derive(Clone)]
pub struct SqliteControllerLeaseRepository {
    db: SqliteConn,
}

impl SqliteControllerLeaseRepository {
    /// 使用共享数据库连接创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl ControllerLeaseRepository for SqliteControllerLeaseRepository {
    fn claim_controller(
        &self,
        session_id: &str,
        client_id: &str,
    ) -> RepoFuture<'_, Result<ControllerClaimResult, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        let client_id = client_id.to_owned();
        Box::pin(async move {
            let tx = db.begin().await?;
            let model = load_session(&tx, &session_id).await?;
            if let Some(current_client) = model.controller_client_id.clone() {
                let controller = SessionController {
                    client_id: current_client.clone(),
                    lease_epoch: mappers::to_u64(model.controller_lease_epoch),
                };
                tx.commit().await?;
                return Ok(ControllerClaimResult {
                    leased: current_client == client_id,
                    controller: Some(controller),
                });
            }
            let next_epoch = mappers::to_u64(model.controller_lease_epoch).saturating_add(1);
            let now = now_ms();
            update_session_controller(&tx, model, Some(client_id.clone()), Some(next_epoch), now)
                .await?;
            append_event_in_connection(
                &tx,
                &session_id,
                EventKind::ControllerClaimed,
                controller_payload(&client_id, next_epoch),
                now,
            )
            .await?;
            tx.commit().await?;
            Ok(ControllerClaimResult {
                leased: true,
                controller: Some(SessionController {
                    client_id,
                    lease_epoch: next_epoch,
                }),
            })
        })
    }

    fn release_controller(
        &self,
        session_id: &str,
        client_id: &str,
        lease_epoch: u64,
    ) -> RepoFuture<'_, Result<ControllerMutationResult, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        let client_id = client_id.to_owned();
        Box::pin(async move {
            let tx = db.begin().await?;
            let model = load_session(&tx, &session_id).await?;
            let current = current_controller(&model);
            let matches = current.as_ref().is_some_and(|controller| {
                controller.client_id == client_id && controller.lease_epoch == lease_epoch
            });
            if !matches {
                tx.commit().await?;
                return Ok(ControllerMutationResult {
                    applied: false,
                    controller: current,
                });
            }
            let now = now_ms();
            update_session_controller(&tx, model, None, None, now).await?;
            append_event_in_connection(
                &tx,
                &session_id,
                EventKind::ControllerReleased,
                controller_payload(&client_id, lease_epoch),
                now,
            )
            .await?;
            tx.commit().await?;
            Ok(ControllerMutationResult {
                applied: true,
                controller: None,
            })
        })
    }

    fn transfer_controller(
        &self,
        session_id: &str,
        from_client_id: &str,
        to_client_id: &str,
        lease_epoch: u64,
    ) -> RepoFuture<'_, Result<ControllerMutationResult, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        let from_client_id = from_client_id.to_owned();
        let to_client_id = to_client_id.to_owned();
        Box::pin(async move {
            validate_transfer_target(&from_client_id, &to_client_id)?;
            let tx = db.begin().await?;
            let model = load_session(&tx, &session_id).await?;
            let current = current_controller(&model);
            let matches = current.as_ref().is_some_and(|controller| {
                controller.client_id == from_client_id && controller.lease_epoch == lease_epoch
            });
            if !matches {
                tx.commit().await?;
                return Ok(ControllerMutationResult {
                    applied: false,
                    controller: current,
                });
            }
            let next_epoch = lease_epoch.saturating_add(1);
            let now = now_ms();
            persist_transfer(TransferWrite {
                tx: &tx,
                session_id: &session_id,
                model,
                from_client_id: &from_client_id,
                to_client_id: &to_client_id,
                next_epoch,
                now,
            })
            .await?;
            tx.commit().await?;
            Ok(ControllerMutationResult {
                applied: true,
                controller: Some(SessionController {
                    client_id: to_client_id,
                    lease_epoch: next_epoch,
                }),
            })
        })
    }

    fn validate_controller(
        &self,
        session_id: &str,
        client_id: &str,
        lease_epoch: u64,
    ) -> RepoFuture<'_, Result<bool, StoreError>> {
        let db = self.db.clone();
        let session_id = session_id.to_owned();
        let client_id = client_id.to_owned();
        Box::pin(async move {
            let model = load_session(&db, &session_id).await?;
            Ok(
                model.controller_client_id.as_deref() == Some(client_id.as_str())
                    && mappers::to_u64(model.controller_lease_epoch) == lease_epoch,
            )
        })
    }
}

fn current_controller(model: &entities::session::Model) -> Option<SessionController> {
    model
        .controller_client_id
        .clone()
        .map(|client_id| SessionController {
            client_id,
            lease_epoch: mappers::to_u64(model.controller_lease_epoch),
        })
}

fn validate_transfer_target(from_client_id: &str, to_client_id: &str) -> Result<(), StoreError> {
    if to_client_id.trim().is_empty() || to_client_id == from_client_id {
        return Err(StoreError::InvalidControllerTransfer(
            "目标客户端不能为空且不能与当前 controller 相同",
        ));
    }
    Ok(())
}

async fn update_session_controller(
    tx: &sea_orm::DatabaseTransaction,
    model: entities::session::Model,
    client_id: Option<String>,
    lease_epoch: Option<u64>,
    now: u64,
) -> Result<(), StoreError> {
    let mut active = model.into_active_model();
    active.controller_client_id = ActiveValue::Set(client_id);
    if let Some(epoch) = lease_epoch {
        active.controller_lease_epoch = ActiveValue::Set(mappers::to_i64(epoch));
    }
    active.updated_at_ms = ActiveValue::Set(mappers::to_i64(now));
    active.update(tx).await?;
    Ok(())
}

fn controller_payload(client_id: &str, lease_epoch: u64) -> Value {
    json!({
        event_payload::CLIENT_ID: client_id,
        event_payload::LEASE_EPOCH: lease_epoch,
    })
}

struct TransferWrite<'a> {
    tx: &'a sea_orm::DatabaseTransaction,
    session_id: &'a str,
    model: entities::session::Model,
    from_client_id: &'a str,
    to_client_id: &'a str,
    next_epoch: u64,
    now: u64,
}

async fn persist_transfer(write: TransferWrite<'_>) -> Result<(), StoreError> {
    update_session_controller(
        write.tx,
        write.model,
        Some(write.to_client_id.to_owned()),
        Some(write.next_epoch),
        write.now,
    )
    .await?;
    let payload = json!({
        event_payload::FROM_CLIENT_ID: write.from_client_id,
        event_payload::TO_CLIENT_ID: write.to_client_id,
        event_payload::LEASE_EPOCH: write.next_epoch,
    });
    append_event_in_connection(
        write.tx,
        write.session_id,
        EventKind::ControllerTransferred,
        payload,
        write.now,
    )
    .await?;
    Ok(())
}
