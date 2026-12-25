//! 配置定义、覆盖值与审计历史实体到领域对象映射。

use crate::config_system::{
    ConfigDefinition, ConfigError, ConfigHistoryEntry, ConfigScopeType, ConfigValue,
    ConfigValueType,
};
use crate::infrastructure::persistence::entities;

use super::common::to_u64;

pub(crate) fn config_definition_to_domain(
    model: entities::config_definition::Model,
) -> Result<ConfigDefinition, ConfigError> {
    let tags: Vec<String> = serde_json::from_str(&model.tags_json)
        .map_err(|error| ConfigError::Store(format!("配置 tags 损坏：{error}")))?;
    let value_type = ConfigValueType::parse(&model.value_type)
        .ok_or_else(|| ConfigError::Store(format!("未知配置类型：{}", model.value_type)))?;
    let default_value = serde_json::from_str(&model.default_value_json)
        .map_err(|error| ConfigError::Store(format!("配置默认值损坏：{error}")))?;
    let constraints = serde_json::from_str(&model.constraints_json)
        .map_err(|error| ConfigError::Store(format!("配置约束损坏：{error}")))?;
    Ok(ConfigDefinition {
        config_key: model.config_key,
        category: model.category,
        tags,
        value_type,
        default_value,
        description: model.description,
        constraints,
        is_secret_ref: model.is_secret_ref,
        is_editable: model.is_editable,
        created_at_ms: to_u64(model.created_at_ms),
        updated_at_ms: to_u64(model.updated_at_ms),
    })
}

pub(crate) fn config_value_to_domain(
    model: entities::config_value::Model,
) -> Result<ConfigValue, ConfigError> {
    let scope_type = ConfigScopeType::parse(&model.scope_type)
        .ok_or_else(|| ConfigError::Store(format!("未知配置作用域：{}", model.scope_type)))?;
    let value = serde_json::from_str(&model.value_json)
        .map_err(|error| ConfigError::Store(format!("配置值损坏：{error}")))?;
    Ok(ConfigValue {
        config_key: model.config_key,
        scope_type,
        scope_id: model.scope_id,
        value,
        version: to_u64(model.version),
        created_at_ms: to_u64(model.created_at_ms),
        updated_at_ms: to_u64(model.updated_at_ms),
    })
}

pub(crate) fn config_history_to_domain(
    model: entities::config_history::Model,
) -> Result<ConfigHistoryEntry, ConfigError> {
    let scope_type = ConfigScopeType::parse(&model.scope_type)
        .ok_or_else(|| ConfigError::Store(format!("未知配置作用域：{}", model.scope_type)))?;
    let old_value = model
        .old_value_json
        .map(|raw| serde_json::from_str(&raw))
        .transpose()
        .map_err(|error| ConfigError::Store(format!("配置历史旧值损坏：{error}")))?;
    let new_value = model
        .new_value_json
        .map(|raw| serde_json::from_str(&raw))
        .transpose()
        .map_err(|error| ConfigError::Store(format!("配置历史新值损坏：{error}")))?;
    Ok(ConfigHistoryEntry {
        id: model.id,
        config_key: model.config_key,
        scope_type,
        scope_id: model.scope_id,
        old_value,
        new_value,
        actor: model.actor,
        reason: model.reason,
        created_at_ms: to_u64(model.created_at_ms),
    })
}
