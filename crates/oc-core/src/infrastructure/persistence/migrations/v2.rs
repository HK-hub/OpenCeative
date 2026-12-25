//! v2 迁移：消息表增加工具调用与工具结果关联列。

use sea_orm::sea_query::{ColumnDef, Table};
use sea_orm::{ConnectionTrait, DatabaseTransaction};

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;

pub(super) async fn migrate(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    let alter = Table::alter()
        .table(entities::message::Entity)
        .add_column(
            ColumnDef::new(entities::message::Column::ToolCallsJson)
                .text()
                .not_null()
                .default("[]"),
        )
        .to_owned();
    tx.execute(&alter).await?;
    let alter = Table::alter()
        .table(entities::message::Entity)
        .add_column(
            ColumnDef::new(entities::message::Column::ToolCallId)
                .string()
                .null(),
        )
        .to_owned();
    tx.execute(&alter).await?;
    Ok(())
}
