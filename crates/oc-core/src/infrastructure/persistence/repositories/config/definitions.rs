//! 配置定义查询与过滤。

use sea_orm::{EntityTrait, QueryOrder};

use crate::config_system::{ConfigDefinition, ConfigError, ConfigFilter};
use crate::infrastructure::persistence::connection::SqliteConn;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::common::config_db_err;

pub(super) async fn get_definition(
    db: &SqliteConn,
    config_key: &str,
) -> Result<Option<ConfigDefinition>, ConfigError> {
    let model = entities::config_definition::Entity::find_by_id(config_key)
        .one(db)
        .await
        .map_err(config_db_err)?;
    model.map(mappers::config_definition_to_domain).transpose()
}

pub(super) async fn list_definitions(
    db: &SqliteConn,
    filter: ConfigFilter,
) -> Result<Vec<ConfigDefinition>, ConfigError> {
    let models = entities::config_definition::Entity::find()
        .order_by_asc(entities::config_definition::Column::Category)
        .order_by_asc(entities::config_definition::Column::ConfigKey)
        .all(db)
        .await
        .map_err(config_db_err)?;
    let mut definitions = Vec::with_capacity(models.len());
    for model in models {
        let definition = mappers::config_definition_to_domain(model)?;
        if filter
            .category
            .as_deref()
            .is_some_and(|category| category != definition.category)
        {
            continue;
        }
        if filter
            .tag
            .as_deref()
            .is_some_and(|tag| !definition.tags.iter().any(|candidate| candidate == tag))
        {
            continue;
        }
        definitions.push(definition);
    }
    Ok(definitions)
}
