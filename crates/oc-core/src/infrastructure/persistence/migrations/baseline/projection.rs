//! 基线投影表：`session_summaries` 会话摘要检查点。

use sea_orm::DatabaseTransaction;
use sea_orm::sea_query::{ColumnDef, ForeignKey, ForeignKeyAction, Index, Table};

use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::migrations::common::{
    create_index, execute_ddl, i64_required, string_optional, string_pk, string_required,
};

/// 创建会话摘要投影检查点表与更新时间索引。
pub(super) async fn create(tx: &DatabaseTransaction) -> Result<(), StoreError> {
    let mut table = Table::create();
    table
        .table(entities::session_summary::Entity)
        .if_not_exists();
    for column in summary_columns() {
        table.col(column);
    }
    table.foreign_key(
        ForeignKey::create()
            .from(
                entities::session_summary::Entity,
                entities::session_summary::Column::SessionId,
            )
            .to(entities::session::Entity, entities::session::Column::Id)
            .on_delete(ForeignKeyAction::Cascade),
    );
    execute_ddl(tx, table).await?;
    create_index(
        tx,
        Index::create()
            .if_not_exists()
            .name("idx_session_summaries_updated")
            .table(entities::session_summary::Entity)
            .col(entities::session_summary::Column::UpdatedAtMs)
            .to_owned(),
    )
    .await
}

fn summary_columns() -> Vec<ColumnDef> {
    use entities::session_summary::Column;
    vec![
        string_pk(Column::SessionId),
        i64_required(Column::SchemaVersion),
        i64_required(Column::LastEventSeq),
        string_required(Column::Title),
        string_required(Column::Cwd),
        string_optional(Column::ParentSessionId),
        string_optional(Column::ControllerClientId),
        i64_required(Column::ControllerLeaseEpoch),
        i64_required(Column::TurnsStarted),
        i64_required(Column::TurnsCompleted),
        i64_required(Column::TurnsFailed),
        i64_required(Column::TurnsCancelled),
        i64_required(Column::AssistantMessages),
        i64_required(Column::ToolCallsStarted),
        i64_required(Column::ToolCallsCompleted),
        i64_required(Column::ToolCallsFailed),
        i64_required(Column::ApprovalsRequested),
        i64_required(Column::ApprovalsResolved),
        i64_required(Column::Compactions),
        i64_required(Column::RecoveryAttempts),
        i64_required(Column::SubagentsStarted),
        i64_required(Column::SubagentsCompleted),
        i64_required(Column::CreatedAtMs),
        i64_required(Column::UpdatedAtMs),
        i64_required(Column::LastContextTokens),
        i64_required(Column::InputTokensTotal),
        i64_required(Column::OutputTokensTotal),
        i64_required(Column::CacheReadTokensTotal),
        i64_required(Column::CacheWriteTokensTotal),
        string_optional(Column::LastModel),
    ]
}
