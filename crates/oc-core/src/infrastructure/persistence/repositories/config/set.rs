//! 配置值事务写入：版本 CAS、历史与 Outbox 原子提交。

use sea_orm::{
    ActiveModelTrait, ActiveValue, ConnectionTrait, EntityTrait, IntoActiveModel, TransactionTrait,
};
use serde_json::{Value, json};

use crate::config_system::{
    ConfigDefinition, ConfigError, ConfigScopeType, ConfigValue, ConfigWrite,
};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::super::constants::{
    OUTBOX_FIELD_CONFIG_KEY, OUTBOX_FIELD_SCOPE_ID, OUTBOX_FIELD_SCOPE_TYPE, OUTBOX_FIELD_VALUE,
    OUTBOX_FIELD_VERSION,
};
use super::super::helpers::{new_id, now_ms};
use super::common::{config_db_err, config_json_err};
use super::history::{AuditWrite, insert_config_history};
use super::values::{find_config_value, insert_config_outbox};

struct ValueUpsert<'a> {
    write: &'a ConfigWrite,
    existing: Option<entities::config_value::Model>,
    version: u64,
    created_at_ms: u64,
    value_json: &'a str,
    now: u64,
}

pub(super) async fn set_value(
    db: &SqliteConn,
    write: ConfigWrite,
) -> Result<ConfigValue, ConfigError> {
    let tx = db.begin().await.map_err(config_db_err)?;
    let definition = load_definition(&tx, &write.config_key).await?;
    ensure_editable(&definition, &write)?;
    let existing =
        find_config_value(&tx, &write.config_key, write.scope_type, &write.scope_id).await?;
    let existing_domain = existing
        .as_ref()
        .map(|model| mappers::config_value_to_domain(model.clone()))
        .transpose()?;
    let now = now_ms();
    let (version, created_at_ms) = next_version(&write, existing_domain.as_ref(), now)?;
    let value_json = serde_json::to_string(&write.value).map_err(config_json_err)?;
    upsert_value(
        &tx,
        ValueUpsert {
            write: &write,
            existing,
            version,
            created_at_ms,
            value_json: &value_json,
            now,
        },
    )
    .await?;
    insert_audit(&tx, &write, existing_domain.as_ref(), value_json, now).await?;
    insert_config_outbox(&tx, changed_payload(&write, version), now).await?;
    tx.commit().await.map_err(config_db_err)?;
    Ok(ConfigValue {
        config_key: write.config_key,
        scope_type: write.scope_type,
        scope_id: write.scope_id,
        value: write.value,
        version,
        created_at_ms,
        updated_at_ms: now,
    })
}

async fn load_definition<C: ConnectionTrait>(
    connection: &C,
    config_key: &str,
) -> Result<ConfigDefinition, ConfigError> {
    let model = entities::config_definition::Entity::find_by_id(config_key)
        .one(connection)
        .await
        .map_err(config_db_err)?
        .ok_or_else(|| ConfigError::DefinitionNotFound(config_key.to_owned()))?;
    mappers::config_definition_to_domain(model)
}

fn ensure_editable(definition: &ConfigDefinition, write: &ConfigWrite) -> Result<(), ConfigError> {
    if !definition.is_editable || write.scope_type == ConfigScopeType::System {
        return Err(ConfigError::ReadOnly(write.config_key.clone()));
    }
    Ok(())
}

fn next_version(
    write: &ConfigWrite,
    existing: Option<&ConfigValue>,
    now: u64,
) -> Result<(u64, u64), ConfigError> {
    match existing {
        Some(current) => {
            if let Some(expected) = write.expected_version
                && expected != current.version
            {
                return Err(ConfigError::VersionConflict {
                    expected,
                    actual: current.version,
                });
            }
            Ok((current.version.saturating_add(1), current.created_at_ms))
        }
        None => {
            if let Some(expected) = write.expected_version
                && expected != 0
            {
                return Err(ConfigError::VersionConflict {
                    expected,
                    actual: 0,
                });
            }
            Ok((1, now))
        }
    }
}

async fn upsert_value(
    tx: &sea_orm::DatabaseTransaction,
    upsert: ValueUpsert<'_>,
) -> Result<(), ConfigError> {
    if let Some(model) = upsert.existing {
        let mut active = model.into_active_model();
        active.value_json = ActiveValue::Set(upsert.value_json.to_owned());
        active.version = ActiveValue::Set(mappers::to_i64(upsert.version));
        active.updated_at_ms = ActiveValue::Set(mappers::to_i64(upsert.now));
        active.update(tx).await.map_err(config_db_err)?;
    } else {
        entities::config_value::ActiveModel {
            id: ActiveValue::Set(new_id()),
            config_key: ActiveValue::Set(upsert.write.config_key.clone()),
            scope_type: ActiveValue::Set(upsert.write.scope_type.as_str().to_owned()),
            scope_id: ActiveValue::Set(upsert.write.scope_id.clone()),
            value_json: ActiveValue::Set(upsert.value_json.to_owned()),
            version: ActiveValue::Set(mappers::to_i64(upsert.version)),
            created_at_ms: ActiveValue::Set(mappers::to_i64(upsert.created_at_ms)),
            updated_at_ms: ActiveValue::Set(mappers::to_i64(upsert.now)),
        }
        .insert(tx)
        .await
        .map_err(config_db_err)?;
    }
    Ok(())
}

async fn insert_audit(
    tx: &sea_orm::DatabaseTransaction,
    write: &ConfigWrite,
    existing: Option<&ConfigValue>,
    value_json: String,
    now: u64,
) -> Result<(), ConfigError> {
    let old_value_json = existing
        .map(|value| serde_json::to_string(&value.value))
        .transpose()
        .map_err(config_json_err)?;
    insert_config_history(
        tx,
        AuditWrite {
            config_key: &write.config_key,
            scope_type: write.scope_type,
            scope_id: &write.scope_id,
            old_value_json,
            new_value_json: Some(value_json),
            actor: &write.actor,
            reason: write.reason.as_deref(),
            now,
        },
    )
    .await
}

fn changed_payload(write: &ConfigWrite, version: u64) -> Value {
    json!({
        OUTBOX_FIELD_CONFIG_KEY: &write.config_key,
        OUTBOX_FIELD_SCOPE_TYPE: write.scope_type.as_str(),
        OUTBOX_FIELD_SCOPE_ID: &write.scope_id,
        OUTBOX_FIELD_VERSION: version,
        OUTBOX_FIELD_VALUE: &write.value,
    })
}
