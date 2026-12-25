//! 配置中心管理 RPC 处理器。

use oc_protocol::{
    ConfigGetParams, ConfigHistoryParams, ConfigHistoryResult, ConfigListParams, ConfigListResult,
    ConfigResolvedDto, ConfigSetParams, ConfigUnsetParams, ConfigUnsetResult, JsonRpcErrorCode,
    RequestId, RpcResponse,
};
use serde_json::Value;

use crate::config_system::{
    ConfigFilter, ConfigResolver, ConfigScopeType, ConfigWrite, EffectiveScope,
};

use super::super::response::{
    config_definition_dto, config_error_response, config_history_entry_dto, config_value_dto,
    parse_params, rpc_error, rpc_success,
};
use super::super::service::CoreService;

impl CoreService {
    pub(in crate::rpc) async fn handle_config_list(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: ConfigListParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self
            .config_service
            .list_definitions(ConfigFilter {
                category: params.category,
                tag: params.tag,
            })
            .await
        {
            Ok(definitions) => rpc_success(
                id,
                &ConfigListResult {
                    definitions: definitions.into_iter().map(config_definition_dto).collect(),
                },
            ),
            Err(error) => config_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_config_get(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: ConfigGetParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        let scope = EffectiveScope {
            project_id: params.project_id,
            mode: params.mode,
            agent_profile: params.agent_profile,
            session_id: params.session_id,
        };
        match self
            .config_service
            .resolve(&params.config_key, &scope)
            .await
        {
            Ok(resolved) => rpc_success(
                id,
                &ConfigResolvedDto {
                    definition: config_definition_dto(resolved.definition),
                    value: resolved.value,
                    source_scope_type: resolved
                        .source_scope_type
                        .map(|scope| scope.as_str().to_owned()),
                    source_scope_id: resolved.source_scope_id,
                    source_version: resolved.source_version,
                },
            ),
            Err(error) => config_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_config_set(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: ConfigSetParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        let Some(scope_type) = ConfigScopeType::parse(&params.scope_type) else {
            return invalid_scope_type(id, &params.scope_type);
        };
        match self
            .config_service
            .set(ConfigWrite {
                config_key: params.config_key,
                scope_type,
                scope_id: params.scope_id,
                value: params.value,
                expected_version: params.expected_version,
                actor: params.actor,
                reason: params.reason,
            })
            .await
        {
            Ok(value) => rpc_success(id, &config_value_dto(value)),
            Err(error) => config_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_config_unset(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: ConfigUnsetParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        let Some(scope_type) = ConfigScopeType::parse(&params.scope_type) else {
            return invalid_scope_type(id, &params.scope_type);
        };
        match self
            .config_service
            .unset(&params.config_key, scope_type, &params.scope_id)
            .await
        {
            Ok(removed) => rpc_success(id, &ConfigUnsetResult { removed }),
            Err(error) => config_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_config_history(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: ConfigHistoryParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self
            .config_service
            .history(&params.config_key, params.limit.unwrap_or(0))
            .await
        {
            Ok(entries) => rpc_success(
                id,
                &ConfigHistoryResult {
                    entries: entries.into_iter().map(config_history_entry_dto).collect(),
                },
            ),
            Err(error) => config_error_response(id, error),
        }
    }
}

fn invalid_scope_type(id: RequestId, scope_type: &str) -> RpcResponse {
    rpc_error(
        id,
        JsonRpcErrorCode::INVALID_PARAMS,
        format!("未知配置作用域类型：{scope_type}"),
    )
}
