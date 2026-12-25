//! 配置中心应用服务：校验、写入、删除与历史查询。

use std::sync::Arc;

use crate::domain::repositories::ConfigRepository;

use super::ports::ConfigValidator;
use super::types::{
    ConfigDefinition, ConfigError, ConfigFilter, ConfigHistoryEntry, ConfigScopeType, ConfigValue,
    ConfigWrite,
};
use super::validator::validate_scope;

/// 配置中心应用服务；CLI、GUI、SDK 共用同一套校验/解析/审计能力。
#[derive(Clone)]
pub struct ConfigService {
    pub(super) configs: Arc<dyn ConfigRepository>,
    validator: Arc<dyn ConfigValidator>,
}

impl ConfigService {
    /// 创建配置服务。
    pub fn new(configs: Arc<dyn ConfigRepository>, validator: Arc<dyn ConfigValidator>) -> Self {
        Self { configs, validator }
    }

    /// 列出配置定义。
    pub async fn list_definitions(
        &self,
        filter: ConfigFilter,
    ) -> Result<Vec<ConfigDefinition>, ConfigError> {
        self.configs.list_definitions(filter).await
    }

    /// 读取单个配置定义。
    pub async fn get_definition(&self, config_key: &str) -> Result<ConfigDefinition, ConfigError> {
        self.configs
            .get_definition(config_key)
            .await?
            .ok_or_else(|| ConfigError::DefinitionNotFound(config_key.to_owned()))
    }

    /// 校验并写入作用域覆盖值。
    pub async fn set(&self, write: ConfigWrite) -> Result<ConfigValue, ConfigError> {
        let definition = self.get_definition(&write.config_key).await?;
        self.validator.validate(&definition, &write)?;
        self.configs.set_value(write).await
    }

    /// 删除作用域覆盖值；不存在时返回 `false`。
    pub async fn unset(
        &self,
        config_key: &str,
        scope_type: ConfigScopeType,
        scope_id: &str,
    ) -> Result<bool, ConfigError> {
        let definition = self.get_definition(config_key).await?;
        if !definition.is_editable || scope_type == ConfigScopeType::System {
            return Err(ConfigError::ReadOnly(config_key.to_owned()));
        }
        validate_scope(&scope_type, scope_id)?;
        self.configs
            .delete_value(config_key, scope_type, scope_id)
            .await
    }

    /// 查询配置变更历史。
    pub async fn history(
        &self,
        config_key: &str,
        limit: u32,
    ) -> Result<Vec<ConfigHistoryEntry>, ConfigError> {
        self.get_definition(config_key).await?;
        self.configs.history(config_key, limit).await
    }
}
