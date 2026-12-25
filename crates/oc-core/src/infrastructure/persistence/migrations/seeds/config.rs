//! 配置种子数据结构与事务内写入器。

use sea_orm::{ActiveModelTrait, ActiveValue, DatabaseTransaction};

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::migrations::common::i64_now;

#[derive(Clone, Copy)]
pub(crate) struct SeedConfig {
    pub(crate) key: &'static str,
    pub(crate) category: &'static str,
    pub(crate) tags_json: &'static str,
    pub(crate) value_type: &'static str,
    pub(crate) default_value_json: &'static str,
    pub(crate) description: &'static str,
    pub(crate) constraints_json: &'static str,
    pub(crate) is_secret_ref: bool,
}

pub(crate) async fn seed_configs(
    tx: &DatabaseTransaction,
    seeds: Vec<SeedConfig>,
) -> Result<(), StoreError> {
    let now = i64_now();
    for seed in seeds {
        entities::config_definition::ActiveModel {
            config_key: ActiveValue::Set(seed.key.to_owned()),
            category: ActiveValue::Set(seed.category.to_owned()),
            tags_json: ActiveValue::Set(seed.tags_json.to_owned()),
            value_type: ActiveValue::Set(seed.value_type.to_owned()),
            default_value_json: ActiveValue::Set(seed.default_value_json.to_owned()),
            description: ActiveValue::Set(seed.description.to_owned()),
            constraints_json: ActiveValue::Set(seed.constraints_json.to_owned()),
            is_secret_ref: ActiveValue::Set(seed.is_secret_ref),
            is_editable: ActiveValue::Set(true),
            created_at_ms: ActiveValue::Set(now),
            updated_at_ms: ActiveValue::Set(now),
        }
        .insert(tx)
        .await?;
    }
    Ok(())
}
