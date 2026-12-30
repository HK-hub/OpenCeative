//! ConfigRepository 端口到 SeaORM 适配器。

use crate::config_system::{
    ConfigDefinition, ConfigError, ConfigFilter, ConfigHistoryEntry, ConfigScopeType, ConfigValue,
    ConfigWrite,
};
use crate::domain::repositories::{ConfigRepository, RepoFuture};
use crate::infrastructure::persistence::connection::SqliteConn;

use super::{definitions, delete, history, set, values};

/// SQLite 配置中心仓储实现。
#[derive(Clone)]
pub struct SqliteConfigRepository {
    db: SqliteConn,
}

impl SqliteConfigRepository {
    /// 使用共享数据库连接创建仓储。
    pub(crate) fn new(db: SqliteConn) -> Self {
        Self { db }
    }
}

impl ConfigRepository for SqliteConfigRepository {
    fn get_definition(
        &self,
        config_key: &str,
    ) -> RepoFuture<'_, Result<Option<ConfigDefinition>, ConfigError>> {
        let db = self.db.clone();
        let config_key = config_key.to_owned();
        Box::pin(async move { definitions::get_definition(&db, &config_key).await })
    }

    fn list_definitions(
        &self,
        filter: ConfigFilter,
    ) -> RepoFuture<'_, Result<Vec<ConfigDefinition>, ConfigError>> {
        let db = self.db.clone();
        Box::pin(async move { definitions::list_definitions(&db, filter).await })
    }

    fn get_value(
        &self,
        config_key: &str,
        scope_type: ConfigScopeType,
        scope_id: &str,
    ) -> RepoFuture<'_, Result<Option<ConfigValue>, ConfigError>> {
        let db = self.db.clone();
        let config_key = config_key.to_owned();
        let scope_id = scope_id.to_owned();
        Box::pin(async move { values::get_value(&db, &config_key, scope_type, &scope_id).await })
    }

    fn list_values(
        &self,
        config_key: &str,
    ) -> RepoFuture<'_, Result<Vec<ConfigValue>, ConfigError>> {
        let db = self.db.clone();
        let config_key = config_key.to_owned();
        Box::pin(async move { values::list_values(&db, &config_key).await })
    }

    fn list_scope_values(
        &self,
        scope_type: ConfigScopeType,
        scope_id: &str,
    ) -> RepoFuture<'_, Result<Vec<ConfigValue>, ConfigError>> {
        let db = self.db.clone();
        let scope_id = scope_id.to_owned();
        Box::pin(async move { values::list_scope_values(&db, scope_type, &scope_id).await })
    }

    fn set_value(&self, write: ConfigWrite) -> RepoFuture<'_, Result<ConfigValue, ConfigError>> {
        let db = self.db.clone();
        Box::pin(async move { set::set_value(&db, write).await })
    }

    fn delete_value(
        &self,
        config_key: &str,
        scope_type: ConfigScopeType,
        scope_id: &str,
    ) -> RepoFuture<'_, Result<bool, ConfigError>> {
        let db = self.db.clone();
        let config_key = config_key.to_owned();
        let scope_id = scope_id.to_owned();
        Box::pin(async move { delete::delete_value(&db, &config_key, scope_type, &scope_id).await })
    }

    fn history(
        &self,
        config_key: &str,
        limit: u32,
    ) -> RepoFuture<'_, Result<Vec<ConfigHistoryEntry>, ConfigError>> {
        let db = self.db.clone();
        let config_key = config_key.to_owned();
        Box::pin(async move { history::history(&db, &config_key, limit).await })
    }
}
