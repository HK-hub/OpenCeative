//! v6 迁移：多搜索引擎配置种子、provider 枚举更新与 v5 Brave 覆盖值迁移。

use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, DatabaseTransaction, EntityTrait, QueryFilter,
};
use uuid::Uuid;

use crate::config_system::{
    KEY_TOOLS_WEB_SEARCH_API_KEY, KEY_TOOLS_WEB_SEARCH_BASE_URL,
    KEY_TOOLS_WEB_SEARCH_BRAVE_API_KEY, KEY_TOOLS_WEB_SEARCH_BRAVE_BASE_URL,
    KEY_TOOLS_WEB_SEARCH_PROVIDER,
};
use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::migrations::common::i64_now;
use crate::infrastructure::persistence::migrations::seeds::{seed_configs, v6_seeds};

const PROVIDER_CONSTRAINTS_JSON: &str =
    r#"{"allowed_values":["duckduckgo","brave","tavily","exa","firecrawl","perplexity"]}"#;
const PROVIDER_DEFAULT_JSON: &str = r#""duckduckgo""#;
const PROVIDER_DESCRIPTION: &str = "当前 Web 搜索 provider（duckduckgo 免密钥；brave/tavily/exa/firecrawl/perplexity 需配置各自 api_key）";
const LEGACY_BASE_URL_DESCRIPTION: &str =
    "已弃用（仅兼容 v5）：请改用 tools.web_search.brave.base_url";
const LEGACY_API_KEY_DESCRIPTION: &str =
    "已弃用（仅兼容 v5）：请改用 tools.web_search.brave.api_key";

pub(super) async fn migrate(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    seed_configs(tx, v6_seeds()).await?;
    update_provider_definition(tx).await?;
    update_legacy_descriptions(tx).await?;
    copy_legacy_values(
        tx,
        KEY_TOOLS_WEB_SEARCH_BASE_URL,
        KEY_TOOLS_WEB_SEARCH_BRAVE_BASE_URL,
    )
    .await?;
    copy_legacy_values(
        tx,
        KEY_TOOLS_WEB_SEARCH_API_KEY,
        KEY_TOOLS_WEB_SEARCH_BRAVE_API_KEY,
    )
    .await
}

async fn update_provider_definition(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    let Some(model) =
        entities::config_definition::Entity::find_by_id(KEY_TOOLS_WEB_SEARCH_PROVIDER)
            .one(tx)
            .await?
    else {
        return Ok(());
    };
    let mut active: entities::config_definition::ActiveModel = model.into();
    active.default_value_json = ActiveValue::Set(PROVIDER_DEFAULT_JSON.to_owned());
    active.constraints_json = ActiveValue::Set(PROVIDER_CONSTRAINTS_JSON.to_owned());
    active.description = ActiveValue::Set(PROVIDER_DESCRIPTION.to_owned());
    active.updated_at_ms = ActiveValue::Set(i64_now());
    active.update(tx).await?;
    Ok(())
}

async fn update_legacy_descriptions(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    update_description(
        tx,
        KEY_TOOLS_WEB_SEARCH_BASE_URL,
        LEGACY_BASE_URL_DESCRIPTION,
    )
    .await?;
    update_description(tx, KEY_TOOLS_WEB_SEARCH_API_KEY, LEGACY_API_KEY_DESCRIPTION).await
}

async fn update_description(
    tx: &DatabaseTransaction,
    key: &str,
    description: &str,
) -> Result<(), StoreError> {
    let Some(model) = entities::config_definition::Entity::find_by_id(key)
        .one(tx)
        .await?
    else {
        return Ok(());
    };
    let mut active: entities::config_definition::ActiveModel = model.into();
    active.description = ActiveValue::Set(description.to_owned());
    active.updated_at_ms = ActiveValue::Set(i64_now());
    active.update(tx).await?;
    Ok(())
}

async fn copy_legacy_values(
    tx: &DatabaseTransaction,
    from_key: &str,
    to_key: &str,
) -> Result<(), StoreError> {
    let rows = entities::config_value::Entity::find()
        .filter(entities::config_value::Column::ConfigKey.eq(from_key))
        .all(tx)
        .await?;
    for row in rows {
        let existing = entities::config_value::Entity::find()
            .filter(entities::config_value::Column::ConfigKey.eq(to_key))
            .filter(entities::config_value::Column::ScopeType.eq(&row.scope_type))
            .filter(entities::config_value::Column::ScopeId.eq(&row.scope_id))
            .one(tx)
            .await?;
        if existing.is_some() {
            continue;
        }
        let now = i64_now();
        entities::config_value::ActiveModel {
            id: ActiveValue::Set(Uuid::new_v4().to_string()),
            config_key: ActiveValue::Set(to_key.to_owned()),
            scope_type: ActiveValue::Set(row.scope_type.clone()),
            scope_id: ActiveValue::Set(row.scope_id.clone()),
            value_json: ActiveValue::Set(row.value_json.clone()),
            version: ActiveValue::Set(row.version),
            created_at_ms: ActiveValue::Set(now),
            updated_at_ms: ActiveValue::Set(now),
        }
        .insert(tx)
        .await?;
        entities::config_history::ActiveModel {
            id: ActiveValue::Set(Uuid::new_v4().to_string()),
            config_key: ActiveValue::Set(to_key.to_owned()),
            scope_type: ActiveValue::Set(row.scope_type),
            scope_id: ActiveValue::Set(row.scope_id),
            old_value_json: ActiveValue::Set(None),
            new_value_json: ActiveValue::Set(Some(row.value_json)),
            actor: ActiveValue::Set("migration".to_owned()),
            reason: ActiveValue::Set(Some("v6 迁移 v5 Brave 搜索配置".to_owned())),
            created_at_ms: ActiveValue::Set(now),
        }
        .insert(tx)
        .await?;
    }
    Ok(())
}
