//! 从配置解析器读取并收窄类型化配置值。

use serde_json::Value;

use crate::config_system::{ConfigResolver, EffectiveScope};

use super::types::RuntimeConfigError;

pub(crate) async fn string_value(
    resolver: &dyn ConfigResolver,
    key: &str,
    scope: &EffectiveScope,
) -> Result<String, RuntimeConfigError> {
    let value = resolve_value(resolver, key, scope).await?;
    value
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| invalid_value(key, "期望字符串"))
}

pub(crate) async fn string_list_value(
    resolver: &dyn ConfigResolver,
    key: &str,
    scope: &EffectiveScope,
) -> Result<Vec<String>, RuntimeConfigError> {
    let value = resolve_value(resolver, key, scope).await?;
    value
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .map(|item| item.as_str().map(str::to_owned))
                .collect::<Option<Vec<_>>>()
        })
        .ok_or_else(|| invalid_value(key, "期望字符串数组"))
}

pub(crate) async fn optional_string(
    resolver: &dyn ConfigResolver,
    key: &str,
    scope: &EffectiveScope,
) -> Result<Option<String>, RuntimeConfigError> {
    let value = string_value(resolver, key, scope).await?;
    let trimmed = value.trim();
    if trimmed.is_empty() {
        Ok(None)
    } else {
        Ok(Some(trimmed.to_owned()))
    }
}

pub(super) async fn u64_value(
    resolver: &dyn ConfigResolver,
    key: &str,
    scope: &EffectiveScope,
) -> Result<u64, RuntimeConfigError> {
    let value = resolve_value(resolver, key, scope).await?;
    value
        .as_u64()
        .or_else(|| value.as_i64().and_then(|number| u64::try_from(number).ok()))
        .ok_or_else(|| invalid_value(key, "期望非负整数"))
}

pub(super) async fn usize_value(
    resolver: &dyn ConfigResolver,
    key: &str,
    scope: &EffectiveScope,
) -> Result<usize, RuntimeConfigError> {
    let value = u64_value(resolver, key, scope).await?;
    usize::try_from(value).map_err(|_| invalid_value(key, "超出 usize 可表示范围"))
}

pub(super) async fn u16_value(
    resolver: &dyn ConfigResolver,
    key: &str,
    scope: &EffectiveScope,
) -> Result<u16, RuntimeConfigError> {
    let value = u64_value(resolver, key, scope).await?;
    u16::try_from(value).map_err(|_| invalid_value(key, "超出 u16 可表示范围"))
}

pub(super) async fn bool_value(
    resolver: &dyn ConfigResolver,
    key: &str,
    scope: &EffectiveScope,
) -> Result<bool, RuntimeConfigError> {
    let value = resolve_value(resolver, key, scope).await?;
    value
        .as_bool()
        .ok_or_else(|| invalid_value(key, "期望布尔值"))
}

pub(super) async fn json_value(
    resolver: &dyn ConfigResolver,
    key: &str,
    scope: &EffectiveScope,
) -> Result<Value, RuntimeConfigError> {
    resolve_value(resolver, key, scope).await
}

async fn resolve_value(
    resolver: &dyn ConfigResolver,
    key: &str,
    scope: &EffectiveScope,
) -> Result<Value, RuntimeConfigError> {
    let resolved = resolver.resolve(key, scope).await?;
    Ok(resolved.value)
}

pub(crate) fn invalid_value(key: &str, reason: impl Into<String>) -> RuntimeConfigError {
    RuntimeConfigError::InvalidValue {
        key: key.to_owned(),
        reason: reason.into(),
    }
}
