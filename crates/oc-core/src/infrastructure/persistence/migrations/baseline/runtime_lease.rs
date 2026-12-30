//! 基线运行时租约表：worker 进程级互斥与过期接管。

use sea_orm::DatabaseTransaction;
use sea_orm::sea_query::Table;

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::migrations::common::{
    execute_ddl, i64_required, string_pk, string_required,
};

pub(super) async fn create(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    let mut table = Table::create();
    table.table(entities::runtime_lease::Entity).if_not_exists();
    for column in [
        string_pk(entities::runtime_lease::Column::Name),
        string_required(entities::runtime_lease::Column::OwnerId),
        i64_required(entities::runtime_lease::Column::Fence),
        i64_required(entities::runtime_lease::Column::AcquiredAtMs),
        i64_required(entities::runtime_lease::Column::ExpiresAtMs),
        i64_required(entities::runtime_lease::Column::UpdatedAtMs),
    ] {
        table.col(column);
    }
    execute_ddl(tx, table).await
}
