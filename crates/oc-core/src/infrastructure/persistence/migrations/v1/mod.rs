//! v1 初始表结构：项目、会话、对话、审批与运行时基础表。

mod conversation;
mod core;
mod runtime;

use sea_orm::DatabaseTransaction;

use crate::domain::error::StoreError;

pub(super) async fn migrate(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    core::create(tx).await?;
    conversation::create(tx).await?;
    runtime::create(tx).await
}
