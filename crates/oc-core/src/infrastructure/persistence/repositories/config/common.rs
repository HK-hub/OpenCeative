//! 配置仓储错误映射辅助。

use crate::config_system::ConfigError;

pub(super) fn config_db_err(error: sea_orm::DbErr) -> ConfigError {
    ConfigError::Store(error.to_string())
}

pub(super) fn config_json_err(error: serde_json::Error) -> ConfigError {
    ConfigError::Store(format!("配置 JSON 处理失败：{error}"))
}
