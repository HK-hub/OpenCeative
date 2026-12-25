//! 配置解析：按作用域优先级与更新时间选择有效覆盖值。

use std::sync::Arc;

use super::ports::{ConfigFuture, ConfigResolver};
use super::service::ConfigService;
use super::types::{ConfigError, ConfigScopeType, ConfigValue, EffectiveScope, ResolvedConfig};

impl ConfigResolver for ConfigService {
    fn resolve(
        &self,
        config_key: &str,
        scope: &EffectiveScope,
    ) -> ConfigFuture<'_, Result<ResolvedConfig, ConfigError>> {
        let configs = Arc::clone(&self.configs);
        let config_key = config_key.to_owned();
        let scope = scope.clone();
        Box::pin(async move {
            let definition = configs
                .get_definition(&config_key)
                .await?
                .ok_or_else(|| ConfigError::DefinitionNotFound(config_key.clone()))?;
            let values = configs.list_values(&config_key).await?;
            let selected = values
                .into_iter()
                .filter(|value| scope_matches(value, &scope))
                .max_by_key(|value| (value.scope_type.priority(), value.updated_at_ms));
            Ok(match selected {
                Some(value) => ResolvedConfig {
                    definition,
                    value: value.value,
                    source_scope_type: Some(value.scope_type),
                    source_scope_id: Some(value.scope_id),
                    source_version: Some(value.version),
                },
                None => ResolvedConfig {
                    definition: definition.clone(),
                    value: definition.default_value.clone(),
                    source_scope_type: None,
                    source_scope_id: None,
                    source_version: None,
                },
            })
        })
    }
}

fn scope_matches(value: &ConfigValue, scope: &EffectiveScope) -> bool {
    match value.scope_type {
        ConfigScopeType::System | ConfigScopeType::User => true,
        ConfigScopeType::Project => scope.project_id.as_deref() == Some(value.scope_id.as_str()),
        ConfigScopeType::Mode => scope.mode.as_deref() == Some(value.scope_id.as_str()),
        ConfigScopeType::AgentProfile => {
            scope.agent_profile.as_deref() == Some(value.scope_id.as_str())
        }
        ConfigScopeType::Session => scope.session_id.as_deref() == Some(value.scope_id.as_str()),
    }
}
