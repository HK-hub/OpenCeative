//! v5 迁移：Web 抓取与搜索工具的可配置预算、端点与凭据引用种子。

use sea_orm::DatabaseTransaction;

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::migrations::seeds::{seed_configs, v5_seeds};

pub(super) async fn migrate(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    seed_configs(tx, v5_seeds()).await
}
