//! 默认配置校验器：类型、约束、只读、作用域与凭据引用检查。

use serde_json::Value;

use super::constants::CREDENTIAL_REF_PREFIX;
use super::ports::ConfigValidator;
use super::types::{ConfigDefinition, ConfigError, ConfigScopeType, ConfigValueType, ConfigWrite};

/// 默认配置校验器：类型检查、约束检查、只读与凭据引用检查。
#[derive(Debug, Default)]
pub struct DefaultConfigValidator;

impl ConfigValidator for DefaultConfigValidator {
    fn validate(
        &self,
        definition: &ConfigDefinition,
        write: &ConfigWrite,
    ) -> Result<(), ConfigError> {
        if !definition.is_editable || write.scope_type == ConfigScopeType::System {
            return Err(ConfigError::ReadOnly(write.config_key.clone()));
        }
        validate_scope(&write.scope_type, &write.scope_id)?;
        validate_type(definition, &write.value)
    }
}

/// 校验作用域类型与 scope_id 的组合约束。
pub(super) fn validate_scope(
    scope_type: &ConfigScopeType,
    scope_id: &str,
) -> Result<(), ConfigError> {
    let requires_id = matches!(
        scope_type,
        ConfigScopeType::Project
            | ConfigScopeType::Mode
            | ConfigScopeType::AgentProfile
            | ConfigScopeType::Session
    );
    if requires_id && scope_id.trim().is_empty() {
        return Err(ConfigError::InvalidScope(format!(
            "作用域 {} 需要非空 scope_id",
            scope_type.as_str()
        )));
    }
    if !requires_id && !scope_id.is_empty() {
        return Err(ConfigError::InvalidScope(format!(
            "作用域 {} 的 scope_id 必须为空",
            scope_type.as_str()
        )));
    }
    Ok(())
}

fn validate_type(definition: &ConfigDefinition, value: &Value) -> Result<(), ConfigError> {
    if !type_matches(definition.value_type, value) {
        return Err(ConfigError::InvalidType(format!(
            "{} 期望 {}，实际为 {value}",
            definition.config_key,
            definition.value_type.as_str()
        )));
    }
    validate_constraints(definition, value)?;
    validate_secret_definition(definition)
}

fn type_matches(value_type: ConfigValueType, value: &Value) -> bool {
    match value_type {
        ConfigValueType::String | ConfigValueType::Path | ConfigValueType::Enum => {
            value.is_string()
        }
        ConfigValueType::Integer | ConfigValueType::DurationMs => value.is_i64() || value.is_u64(),
        ConfigValueType::Number => value.is_number(),
        ConfigValueType::Boolean => value.is_boolean(),
        ConfigValueType::Json => true,
        ConfigValueType::StringList => value
            .as_array()
            .is_some_and(|items| items.iter().all(Value::is_string)),
        ConfigValueType::CredentialRef => value
            .as_str()
            .is_some_and(|reference| reference.starts_with(CREDENTIAL_REF_PREFIX)),
    }
}

fn validate_constraints(definition: &ConfigDefinition, value: &Value) -> Result<(), ConfigError> {
    let key = &definition.config_key;
    if let Some(allowed) = definition
        .constraints
        .get("allowed_values")
        .and_then(Value::as_array)
        && !allowed.iter().any(|candidate| candidate == value)
    {
        return Err(ConfigError::InvalidValue(format!(
            "{key} 的值必须是 allowed_values 之一"
        )));
    }
    if let Some(number) = value.as_i64() {
        validate_number_range(key, &definition.constraints, number)?;
    }
    if let Some(items) = value.as_array()
        && let Some(allowed) = definition
            .constraints
            .get("allowed_items")
            .and_then(Value::as_array)
        && let Some(invalid) = items
            .iter()
            .find(|item| !allowed.iter().any(|candidate| candidate == *item))
    {
        return Err(ConfigError::InvalidValue(format!(
            "{key} 包含不允许的列表项：{invalid}"
        )));
    }
    if let Some(text) = value.as_str()
        && let Some(max_length) = definition
            .constraints
            .get("max_length")
            .and_then(Value::as_u64)
        && u64::try_from(text.chars().count()).unwrap_or(u64::MAX) > max_length
    {
        return Err(ConfigError::InvalidValue(format!(
            "{key} 长度不能超过 {max_length}"
        )));
    }
    Ok(())
}

fn validate_number_range(key: &str, constraints: &Value, number: i64) -> Result<(), ConfigError> {
    if let Some(min) = constraints.get("min").and_then(Value::as_i64)
        && number < min
    {
        return Err(ConfigError::InvalidValue(format!("{key} 不能小于 {min}")));
    }
    if let Some(max) = constraints.get("max").and_then(Value::as_i64)
        && number > max
    {
        return Err(ConfigError::InvalidValue(format!("{key} 不能大于 {max}")));
    }
    Ok(())
}

fn validate_secret_definition(definition: &ConfigDefinition) -> Result<(), ConfigError> {
    if definition.is_secret_ref && definition.value_type != ConfigValueType::CredentialRef {
        return Err(ConfigError::InvalidType(format!(
            "{} 标记为 secret_ref，但类型不是 credential_ref",
            definition.config_key
        )));
    }
    Ok(())
}
