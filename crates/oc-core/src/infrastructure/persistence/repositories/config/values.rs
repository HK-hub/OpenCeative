//! 配置作用域值查询与配置变更 Outbox 写入。

use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter,
    QueryOrder,
};
use serde_json::Value;

use crate::config_system::{ConfigError, ConfigScopeType, ConfigValue};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::super::constants::OUTBOX_TOPIC_CONFIG_CHANGED;
use super::common::{config_db_err, config_json_err};

pub(super) async fn get_value(
    db: &SqliteConn,
    config_key: &str,
    scope_type: ConfigScopeType,
    scope_id: &str,
) -> Result<Option<ConfigValue>, ConfigError> {
    let model = find_config_value(db, config_key, scope_type, scope_id).await?;
    model.map(mappers::config_value_to_domain).transpose()
}

pub(super) async fn list_values(
    db: &SqliteConn,
    config_key: &str,
) -> Result<Vec<ConfigValue>, ConfigError> {
    let models = entities::config_value::Entity::find()
        .filter(entities::config_value::Column::ConfigKey.eq(config_key))
        .order_by_asc(entities::config_value::Column::UpdatedAtMs)
        .all(db)
        .await
        .map_err(config_db_err)?;
    models
        .into_iter()
        .map(mappers::config_value_to_domain)
        .collect()
}

pub(super) async fn list_scope_values(
    db: &SqliteConn,
    scope_type: ConfigScopeType,
    scope_id: &str,
) -> Result<Vec<ConfigValue>, ConfigError> {
    let models = entities::config_value::Entity::find()
        .filter(entities::config_value::Column::ScopeType.eq(scope_type.as_str()))
        .filter(entities::config_value::Column::ScopeId.eq(scope_id))
        .order_by_asc(entities::config_value::Column::ConfigKey)
        .all(db)
        .await
        .map_err(config_db_err)?;
    models
        .into_iter()
        .map(mappers::config_value_to_domain)
        .collect()
}

pub(super) async fn find_config_value<C: ConnectionTrait>(
    connection: &C,
    config_key: &str,
    scope_type: ConfigScopeType,
    scope_id: &str,
) -> Result<Option<entities::config_value::Model>, ConfigError> {
    entities::config_value::Entity::find()
        .filter(entities::config_value::Column::ConfigKey.eq(config_key))
        .filter(entities::config_value::Column::ScopeType.eq(scope_type.as_str()))
        .filter(entities::config_value::Column::ScopeId.eq(scope_id))
        .one(connection)
        .await
        .map_err(config_db_err)
}

pub(super) async fn insert_config_outbox<C: ConnectionTrait>(
    connection: &C,
    payload: Value,
    now_ms: u64,
) -> Result<(), ConfigError> {
    let payload_json = serde_json::to_string(&payload).map_err(config_json_err)?;
    entities::outbox_event::ActiveModel {
        id: ActiveValue::NotSet,
        topic: ActiveValue::Set(OUTBOX_TOPIC_CONFIG_CHANGED.to_owned()),
        payload_json: ActiveValue::Set(payload_json),
        created_at_ms: ActiveValue::Set(mappers::to_i64(now_ms)),
        attempts: ActiveValue::Set(0),
        available_at_ms: ActiveValue::Set(0),
        last_error: ActiveValue::Set(None),
        dispatched_at_ms: ActiveValue::Set(None),
        dead_at_ms: ActiveValue::Set(None),
    }
    .insert(connection)
    .await
    .map_err(config_db_err)?;
    Ok(())
}
