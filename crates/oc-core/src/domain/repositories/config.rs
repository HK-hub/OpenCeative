//! 配置中心仓储端口。

use crate::config_system::{
    ConfigDefinition, ConfigError, ConfigFilter, ConfigHistoryEntry, ConfigScopeType, ConfigValue,
    ConfigWrite,
};

use super::RepoFuture;

/// 配置中心仓储接口；SQLite 等适配器通过 mapper 实现。
pub trait ConfigRepository: Send + Sync {
    /// 读取配置定义。
    fn get_definition(
        &self,
        config_key: &str,
    ) -> RepoFuture<'_, Result<Option<ConfigDefinition>, ConfigError>>;
    /// 按分类/标签列出配置定义。
    fn list_definitions(
        &self,
        filter: ConfigFilter,
    ) -> RepoFuture<'_, Result<Vec<ConfigDefinition>, ConfigError>>;
    /// 读取单个作用域覆盖值。
    fn get_value(
        &self,
        config_key: &str,
        scope_type: ConfigScopeType,
        scope_id: &str,
    ) -> RepoFuture<'_, Result<Option<ConfigValue>, ConfigError>>;
    /// 列出某个键的全部作用域覆盖值。
    fn list_values(
        &self,
        config_key: &str,
    ) -> RepoFuture<'_, Result<Vec<ConfigValue>, ConfigError>>;
    /// 列出某个作用域下的全部覆盖值。
    fn list_scope_values(
        &self,
        scope_type: ConfigScopeType,
        scope_id: &str,
    ) -> RepoFuture<'_, Result<Vec<ConfigValue>, ConfigError>>;
    /// 写入覆盖值、历史与 `config.changed` Outbox（同一事务）。
    fn set_value(&self, write: ConfigWrite) -> RepoFuture<'_, Result<ConfigValue, ConfigError>>;
    /// 删除覆盖值、写历史与 Outbox（同一事务）。
    fn delete_value(
        &self,
        config_key: &str,
        scope_type: ConfigScopeType,
        scope_id: &str,
    ) -> RepoFuture<'_, Result<bool, ConfigError>>;
    /// 查询配置变更历史。
    fn history(
        &self,
        config_key: &str,
        limit: u32,
    ) -> RepoFuture<'_, Result<Vec<ConfigHistoryEntry>, ConfigError>>;
}
