//! 迁移共享工具：时间戳与 DDL 执行辅助。

use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{ColumnDef, IndexCreateStatement, IntoIden, TableCreateStatement};

use crate::domain::error::StoreError;
use crate::harness::clock::{Clock, SystemClock};

pub(super) fn i64_now() -> i64 {
    i64::try_from(SystemClock.now_ms()).unwrap_or(i64::MAX)
}

pub(super) async fn execute_ddl<C: ConnectionTrait>(
    connection: &C,
    table: TableCreateStatement,
) -> Result<(), StoreError> {
    connection.execute(&table).await?;
    Ok(())
}

pub(super) async fn create_index<C: ConnectionTrait>(
    connection: &C,
    index: IndexCreateStatement,
) -> Result<(), StoreError> {
    connection.execute(&index).await?;
    Ok(())
}

pub(super) fn string_pk(name: impl IntoIden) -> ColumnDef {
    ColumnDef::new(name)
        .string()
        .not_null()
        .primary_key()
        .to_owned()
}

pub(super) fn string_required(name: impl IntoIden) -> ColumnDef {
    ColumnDef::new(name).string().not_null().to_owned()
}

pub(super) fn string_optional(name: impl IntoIden) -> ColumnDef {
    ColumnDef::new(name).string().null().to_owned()
}

pub(super) fn i64_required(name: impl IntoIden) -> ColumnDef {
    ColumnDef::new(name).big_integer().not_null().to_owned()
}

pub(super) fn i64_optional(name: impl IntoIden) -> ColumnDef {
    ColumnDef::new(name).big_integer().null().to_owned()
}

pub(super) fn integer_optional(name: impl IntoIden) -> ColumnDef {
    ColumnDef::new(name).integer().null().to_owned()
}

pub(super) fn boolean_required(name: impl IntoIden) -> ColumnDef {
    ColumnDef::new(name).boolean().not_null().to_owned()
}

pub(super) fn blob_optional(name: impl IntoIden) -> ColumnDef {
    ColumnDef::new(name).blob().null().to_owned()
}

pub(super) fn text_required(name: impl IntoIden) -> ColumnDef {
    ColumnDef::new(name).text().not_null().to_owned()
}

pub(super) fn text_optional(name: impl IntoIden) -> ColumnDef {
    ColumnDef::new(name).text().null().to_owned()
}
