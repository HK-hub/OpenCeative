//! Store 配置中心兼容转发。

use crate::config_system::{
    ConfigDefinition, ConfigError, ConfigFilter, ConfigHistoryEntry, ConfigScopeType, ConfigValue,
    ConfigWrite,
};

use super::facade::Store;

impl Store {
    /// 读取配置定义。
    pub async fn config_get_definition(
        &self,
        config_key: String,
    ) -> Result<Option<ConfigDefinition>, ConfigError> {
        self.repositories.configs.get_definition(&config_key).await
    }

    /// 列出配置定义。
    pub async fn config_list_definitions(
        &self,
        filter: ConfigFilter,
    ) -> Result<Vec<ConfigDefinition>, ConfigError> {
        self.repositories.configs.list_definitions(filter).await
    }

    /// 读取配置值。
    pub async fn config_get_value(
        &self,
        config_key: String,
        scope_type: ConfigScopeType,
        scope_id: String,
    ) -> Result<Option<ConfigValue>, ConfigError> {
        self.repositories
            .configs
            .get_value(&config_key, scope_type, &scope_id)
            .await
    }

    /// 列出配置值。
    pub async fn config_list_values(
        &self,
        config_key: String,
    ) -> Result<Vec<ConfigValue>, ConfigError> {
        self.repositories.configs.list_values(&config_key).await
    }

    /// 写入配置值。
    pub async fn config_set_value(&self, write: ConfigWrite) -> Result<ConfigValue, ConfigError> {
        self.repositories.configs.set_value(write).await
    }

    /// 删除配置值。
    pub async fn config_delete_value(
        &self,
        config_key: String,
        scope_type: ConfigScopeType,
        scope_id: String,
    ) -> Result<bool, ConfigError> {
        self.repositories
            .configs
            .delete_value(&config_key, scope_type, &scope_id)
            .await
    }

    /// 查询配置历史。
    pub async fn config_history(
        &self,
        config_key: String,
        limit: u32,
    ) -> Result<Vec<ConfigHistoryEntry>, ConfigError> {
        self.repositories.configs.history(&config_key, limit).await
    }
}
