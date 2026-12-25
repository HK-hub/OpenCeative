//! 基线建库执行器：开发期单一基线版本，允许破坏性变更，不保留历史升级链。

use sea_orm::sea_query::{ColumnDef, Table};
use sea_orm::{
    ActiveModelTrait, ActiveValue, ConnectionTrait, DatabaseConnection, EntityTrait,
    TransactionTrait,
};

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;

use super::baseline;
use super::common::i64_now;

const SCHEMA_MIGRATIONS_TABLE: &str = "schema_migrations";
const BASELINE_VERSION: i64 = 1;

/// 首次打开时创建单一基线结构；检测到旧版多版本数据库时明确拒绝。
pub(crate) async fn run_migrations(db: &DatabaseConnection) -> Result<(), StoreError> {
    ensure_migrations_table(db).await?;
    let applied = entities::schema_migration::Entity::find().all(db).await?;
    if applied.is_empty() {
        return create_baseline(db).await;
    }
    if applied.len() == 1 && applied[0].version == BASELINE_VERSION {
        return Ok(());
    }
    let versions: Vec<i64> = applied.iter().map(|migration| migration.version).collect();
    Err(StoreError::InvalidData(format!(
        "检测到不兼容的开发期数据库结构（已记录版本 {versions:?}）；稳定前只维护单一基线版本 {BASELINE_VERSION} 且不保证旧库兼容，请删除旧数据库文件后重新启动"
    )))
}

async fn create_baseline(db: &DatabaseConnection) -> Result<(), StoreError> {
    let tx = db.begin().await?;
    baseline::migrate(&tx).await?;
    entities::schema_migration::ActiveModel {
        version: ActiveValue::Set(BASELINE_VERSION),
        applied_at_ms: ActiveValue::Set(i64_now()),
    }
    .insert(&tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

async fn ensure_migrations_table(db: &DatabaseConnection) -> Result<(), StoreError> {
    let table = Table::create()
        .table(SCHEMA_MIGRATIONS_TABLE)
        .if_not_exists()
        .col(
            ColumnDef::new("version")
                .big_integer()
                .not_null()
                .primary_key(),
        )
        .col(ColumnDef::new("applied_at_ms").big_integer().not_null())
        .to_owned();
    db.execute(&table).await?;
    Ok(())
}
