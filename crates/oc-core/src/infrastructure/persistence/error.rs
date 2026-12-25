//! 持久化层的底层错误转换。

use sea_orm::DbErr;

use crate::domain::error::StoreError;

impl From<DbErr> for StoreError {
    fn from(error: DbErr) -> Self {
        Self::Database(error.to_string())
    }
}
