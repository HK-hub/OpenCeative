//! 迁移执行器：检测已应用版本并在事务内向前执行。

use std::collections::HashSet;

use sea_orm::sea_query::{ColumnDef, Table};
use sea_orm::{
    ActiveModelTrait, ActiveValue, ConnectionTrait, DatabaseConnection, EntityTrait,
    TransactionTrait,
};

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;

use super::common::i64_now;
use super::{v1, v2, v3, v4, v5, v6};

const SCHEMA_MIGRATIONS_TABLE: &str = "schema_migrations";

/// 执行全部未应用的迁移。
pub(crate) async fn run_migrations(db: &DatabaseConnection) -> Result<(), StoreError> {
    ensure_migrations_table(db).await?;
    let applied: HashSet<i64> = entities::schema_migration::Entity::find()
        .all(db)
        .await?
        .into_iter()
        .map(|migration| migration.version)
        .collect();
    for version in 1..=6 {
        if !applied.contains(&version) {
            run_migration(db, version).await?;
        }
    }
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

async fn run_migration(db: &DatabaseConnection, version: i64) -> Result<(), StoreError> {
    let tx = db.begin().await?;
    match version {
        1 => v1::migrate(&tx).await?,
        2 => v2::migrate(&tx).await?,
        3 => v3::migrate(&tx).await?,
        4 => v4::migrate(&tx).await?,
        5 => v5::migrate(&tx).await?,
        6 => v6::migrate(&tx).await?,
        other => {
            return Err(StoreError::InvalidData(format!(
                "未知数据库迁移版本：{other}"
            )));
        }
    }
    entities::schema_migration::ActiveModel {
        version: ActiveValue::Set(version),
        applied_at_ms: ActiveValue::Set(i64_now()),
    }
    .insert(&tx)
    .await?;
    tx.commit().await?;
    Ok(())
}
