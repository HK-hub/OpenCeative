//! 配置中心（列出、解析、写入、删除与历史）及权限规则读写的类型化方法。

use oc_protocol::{
    ConfigHistoryParams, ConfigHistoryResult, ConfigSetParams, ConfigUnsetParams,
    ConfigUnsetResult, ConfigValueDto, methods,
};
use serde_json::Value;

use super::CONFIG_ACTOR;
use crate::client::CoreClient;
use crate::error::ClientError;

/// 用户作用域标识（`scope_type = "user"` 时 `scope_id` 为空字符串）。
const SCOPE_USER: &str = super::CONFIG_SCOPE_USER;

impl CoreClient {
    /// 写入用户作用域配置（例如全局权限规则 `permission.rules`）。
    pub async fn set_user_config(
        &self,
        key: &str,
        value: Value,
    ) -> Result<ConfigValueDto, ClientError> {
        self.call(
            methods::CONFIG_SET,
            &ConfigSetParams {
                config_key: key.to_owned(),
                scope_type: SCOPE_USER.to_owned(),
                scope_id: String::new(),
                value,
                expected_version: None,
                actor: CONFIG_ACTOR.to_owned(),
                reason: Some("opencreative-tui 用户设置".to_owned()),
            },
        )
        .await
    }

    /// 删除指定作用域的配置覆盖值。
    pub async fn unset_config(
        &self,
        key: &str,
        scope_type: &str,
        scope_id: &str,
    ) -> Result<ConfigUnsetResult, ClientError> {
        self.call(
            methods::CONFIG_UNSET,
            &ConfigUnsetParams {
                config_key: key.to_owned(),
                scope_type: scope_type.to_owned(),
                scope_id: scope_id.to_owned(),
            },
        )
        .await
    }

    /// 查询配置变更历史（最新在前）。
    pub async fn config_history(
        &self,
        key: &str,
        limit: Option<u32>,
    ) -> Result<Vec<oc_protocol::ConfigHistoryEntryDto>, ClientError> {
        let result: ConfigHistoryResult = self
            .call(
                methods::CONFIG_HISTORY,
                &ConfigHistoryParams {
                    config_key: key.to_owned(),
                    limit,
                },
            )
            .await?;
        Ok(result.entries)
    }
}
