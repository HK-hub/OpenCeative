//! Store 作为 ConfigRepository 的兼容适配器，全部委托给仓储集合。

use crate::config_system::{
    ConfigDefinition, ConfigError, ConfigFilter, ConfigHistoryEntry, ConfigScopeType, ConfigValue,
    ConfigWrite,
};
use crate::domain::repositories::{ConfigRepository, RepoFuture};

use super::facade::Store;

impl ConfigRepository for Store {
    fn get_definition(
        &self,
        config_key: &str,
    ) -> RepoFuture<'_, Result<Option<ConfigDefinition>, ConfigError>> {
        self.repositories().configs.get_definition(config_key)
    }

    fn list_definitions(
        &self,
        filter: ConfigFilter,
    ) -> RepoFuture<'_, Result<Vec<ConfigDefinition>, ConfigError>> {
        self.repositories().configs.list_definitions(filter)
    }

    fn get_value(
        &self,
        config_key: &str,
        scope_type: ConfigScopeType,
        scope_id: &str,
    ) -> RepoFuture<'_, Result<Option<ConfigValue>, ConfigError>> {
        self.repositories()
            .configs
            .get_value(config_key, scope_type, scope_id)
    }

    fn list_values(
        &self,
        config_key: &str,
    ) -> RepoFuture<'_, Result<Vec<ConfigValue>, ConfigError>> {
        self.repositories().configs.list_values(config_key)
    }

    fn set_value(&self, write: ConfigWrite) -> RepoFuture<'_, Result<ConfigValue, ConfigError>> {
        self.repositories().configs.set_value(write)
    }

    fn delete_value(
        &self,
        config_key: &str,
        scope_type: ConfigScopeType,
        scope_id: &str,
    ) -> RepoFuture<'_, Result<bool, ConfigError>> {
        self.repositories()
            .configs
            .delete_value(config_key, scope_type, scope_id)
    }

    fn history(
        &self,
        config_key: &str,
        limit: u32,
    ) -> RepoFuture<'_, Result<Vec<ConfigHistoryEntry>, ConfigError>> {
        self.repositories().configs.history(config_key, limit)
    }
}
