//! 配置变更历史写入与查询。

use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
};

use crate::config_system::{ConfigError, ConfigHistoryEntry, ConfigScopeType, clamp_history_limit};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::super::helpers::{new_id, rowid};
use super::common::config_db_err;

/// 审计历史写入参数集合。
pub(super) struct AuditWrite<'a> {
    pub(super) config_key: &'a str,
    pub(super) scope_type: ConfigScopeType,
    pub(super) scope_id: &'a str,
    pub(super) old_value_json: Option<String>,
    pub(super) new_value_json: Option<String>,
    pub(super) actor: &'a str,
    pub(super) reason: Option<&'a str>,
    pub(super) now: u64,
}

pub(super) async fn insert_config_history(
    tx: &sea_orm::DatabaseTransaction,
    audit: AuditWrite<'_>,
) -> Result<(), ConfigError> {
    entities::config_history::ActiveModel {
        id: ActiveValue::Set(new_id()),
        config_key: ActiveValue::Set(audit.config_key.to_owned()),
        scope_type: ActiveValue::Set(audit.scope_type.as_str().to_owned()),
        scope_id: ActiveValue::Set(audit.scope_id.to_owned()),
        old_value_json: ActiveValue::Set(audit.old_value_json),
        new_value_json: ActiveValue::Set(audit.new_value_json),
        actor: ActiveValue::Set(audit.actor.to_owned()),
        reason: ActiveValue::Set(audit.reason.map(str::to_owned)),
        created_at_ms: ActiveValue::Set(mappers::to_i64(audit.now)),
    }
    .insert(tx)
    .await
    .map_err(config_db_err)?;
    Ok(())
}

pub(super) async fn history(
    db: &SqliteConn,
    config_key: &str,
    limit: u32,
) -> Result<Vec<ConfigHistoryEntry>, ConfigError> {
    let models = entities::config_history::Entity::find()
        .filter(entities::config_history::Column::ConfigKey.eq(config_key))
        .order_by_desc(entities::config_history::Column::CreatedAtMs)
        .order_by_desc(rowid())
        .limit(u64::from(clamp_history_limit(limit)))
        .all(db)
        .await
        .map_err(config_db_err)?;
    models
        .into_iter()
        .map(mappers::config_history_to_domain)
        .collect()
}
