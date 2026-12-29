//! 配置值删除：历史与 Outbox 原子提交。

use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, TransactionTrait};
use serde_json::json;

use crate::config_system::{ConfigError, ConfigScopeType};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::super::constants::{
    OUTBOX_FIELD_CONFIG_KEY, OUTBOX_FIELD_DELETED, OUTBOX_FIELD_SCOPE_ID, OUTBOX_FIELD_SCOPE_TYPE,
    UNSET_ACTOR, UNSET_REASON,
};
use super::super::helpers::now_ms;
use super::common::{config_db_err, config_json_err};
use super::history::{AuditWrite, insert_config_history};
use super::values::{find_config_value, insert_config_outbox};

pub(super) async fn delete_value(
    db: &SqliteConn,
    config_key: &str,
    scope_type: ConfigScopeType,
    scope_id: &str,
) -> Result<bool, ConfigError> {
    let tx = db.begin().await.map_err(config_db_err)?;
    let Some(existing) = find_config_value(&tx, config_key, scope_type, scope_id).await? else {
        return Ok(false);
    };
    let existing_domain = mappers::config_value_to_domain(existing)?;
    delete_row(&tx, config_key, scope_type, scope_id).await?;
    let now = now_ms();
    let old_value_json = serde_json::to_string(&existing_domain.value).map_err(config_json_err)?;
    insert_config_history(
        &tx,
        AuditWrite {
            config_key,
            scope_type,
            scope_id,
            old_value_json: Some(old_value_json),
            new_value_json: None,
            actor: UNSET_ACTOR,
            reason: Some(UNSET_REASON),
            now,
        },
    )
    .await?;
    let payload = json!({
        OUTBOX_FIELD_CONFIG_KEY: config_key,
        OUTBOX_FIELD_SCOPE_TYPE: scope_type.as_str(),
        OUTBOX_FIELD_SCOPE_ID: scope_id,
        OUTBOX_FIELD_DELETED: true,
    });
    insert_config_outbox(&tx, payload, now).await?;
    tx.commit().await.map_err(config_db_err)?;
    Ok(true)
}

async fn delete_row<C: ConnectionTrait>(
    connection: &C,
    config_key: &str,
    scope_type: ConfigScopeType,
    scope_id: &str,
) -> Result<(), ConfigError> {
    entities::config_value::Entity::delete_many()
        .filter(entities::config_value::Column::ConfigKey.eq(config_key))
        .filter(entities::config_value::Column::ScopeType.eq(scope_type.as_str()))
        .filter(entities::config_value::Column::ScopeId.eq(scope_id))
        .exec(connection)
        .await
        .map_err(config_db_err)?;
    Ok(())
}
