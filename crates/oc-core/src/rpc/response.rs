//! JSON-RPC 参数解析、错误映射与配置 DTO 转换。

use oc_protocol::{
    ConfigDefinitionDto, ConfigHistoryEntryDto, ConfigValueDto, JsonRpcErrorCode, RequestId,
    RpcError, RpcResponse,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::config_system::{ConfigDefinition, ConfigError, ConfigHistoryEntry, ConfigValue};
use crate::constants::error_message;
use crate::domain::error::StoreError;
use crate::harness::error::HarnessError;
use crate::harness::provider::ProviderError;

use super::constants::{
    CONFIG_STORE_ERROR_LOG, PROVIDER_ERROR_LOG, STORE_ERROR_LOG, TURN_FAILED_LOG,
};

pub(super) fn parse_params<T: DeserializeOwned>(
    id: RequestId,
    params: Option<Value>,
) -> Result<T, Box<RpcResponse>> {
    let params = params.ok_or_else(|| {
        Box::new(rpc_error(
            id.clone(),
            JsonRpcErrorCode::INVALID_PARAMS,
            error_message::INVALID_PARAMS,
        ))
    })?;
    serde_json::from_value(params).map_err(|error| {
        Box::new(rpc_error(
            id,
            JsonRpcErrorCode::INVALID_PARAMS,
            format!("{}：{error}", error_message::INVALID_PARAMS),
        ))
    })
}

pub(super) fn rpc_success<T: Serialize>(id: RequestId, result: &T) -> RpcResponse {
    RpcResponse::success(id.clone(), result).unwrap_or_else(|error| {
        rpc_error(
            id,
            JsonRpcErrorCode::INTERNAL_ERROR,
            format!("{}：{error}", error_message::RESULT_SERIALIZATION_FAILED),
        )
    })
}

pub(super) fn rpc_error(id: RequestId, code: i32, message: impl Into<String>) -> RpcResponse {
    RpcResponse::error(id, RpcError::new(code, message))
}

pub(super) fn store_error_response(id: RequestId, error: StoreError) -> RpcResponse {
    match error {
        StoreError::ProjectPathNotFound(_) | StoreError::ProjectPathNotDirectory(_) => {
            rpc_error(id, JsonRpcErrorCode::INVALID_PARAMS, error.to_string())
        }
        StoreError::ProjectNotFound(_) | StoreError::SessionNotFound(_) => {
            rpc_error(id, JsonRpcErrorCode::NOT_FOUND, error.to_string())
        }
        StoreError::InvalidControllerTransfer(_) => {
            rpc_error(id, JsonRpcErrorCode::INVALID_PARAMS, error.to_string())
        }
        internal => {
            tracing::error!(error = %internal, "{STORE_ERROR_LOG}");
            rpc_error(
                id,
                JsonRpcErrorCode::INTERNAL_ERROR,
                error_message::INTERNAL_ERROR,
            )
        }
    }
}

pub(super) fn harness_error_response(id: RequestId, error: HarnessError) -> RpcResponse {
    match error {
        HarnessError::Store(store_error) => store_error_response(id, store_error),
        HarnessError::ProviderNotConfigured
        | HarnessError::Provider(ProviderError::NotConfigured) => rpc_error(
            id,
            JsonRpcErrorCode::PROVIDER_NOT_CONFIGURED,
            error_message::PROVIDER_NOT_CONFIGURED,
        ),
        HarnessError::Provider(_) => {
            tracing::warn!(code = "provider_error", "{PROVIDER_ERROR_LOG}");
            rpc_error(
                id,
                JsonRpcErrorCode::PROVIDER_ERROR,
                error_message::PROVIDER_FAILED,
            )
        }
        HarnessError::ActiveTurnExists => {
            rpc_error(id, JsonRpcErrorCode::CONFLICT, error_message::TURN_CONFLICT)
        }
        HarnessError::PromptInput(error) => {
            rpc_error(id, JsonRpcErrorCode::INVALID_PARAMS, error.to_string())
        }
        other => {
            tracing::warn!(code = other.failure_code(), "{TURN_FAILED_LOG}");
            rpc_error(
                id,
                JsonRpcErrorCode::TURN_FAILED,
                error_message::TURN_FAILED,
            )
        }
    }
}

pub(super) fn config_error_response(id: RequestId, error: ConfigError) -> RpcResponse {
    match error {
        ConfigError::DefinitionNotFound(message) | ConfigError::ValueNotFound(message) => {
            rpc_error(id, JsonRpcErrorCode::NOT_FOUND, message)
        }
        ConfigError::InvalidType(message)
        | ConfigError::InvalidValue(message)
        | ConfigError::ReadOnly(message)
        | ConfigError::InvalidScope(message) => {
            rpc_error(id, JsonRpcErrorCode::INVALID_PARAMS, message)
        }
        ConfigError::VersionConflict { expected, actual } => rpc_error(
            id,
            JsonRpcErrorCode::CONFLICT,
            format!("配置版本冲突：期望 {expected}，当前 {actual}"),
        ),
        ConfigError::Store(message) => {
            tracing::error!(error = %message, "{CONFIG_STORE_ERROR_LOG}");
            rpc_error(
                id,
                JsonRpcErrorCode::INTERNAL_ERROR,
                error_message::INTERNAL_ERROR,
            )
        }
    }
}

pub(super) fn config_definition_dto(definition: ConfigDefinition) -> ConfigDefinitionDto {
    ConfigDefinitionDto {
        config_key: definition.config_key,
        category: definition.category,
        tags: definition.tags,
        value_type: definition.value_type.as_str().to_owned(),
        default_value: definition.default_value,
        description: definition.description,
        constraints: definition.constraints,
        is_secret_ref: definition.is_secret_ref,
        is_editable: definition.is_editable,
        created_at_ms: definition.created_at_ms,
        updated_at_ms: definition.updated_at_ms,
    }
}

pub(super) fn config_value_dto(value: ConfigValue) -> ConfigValueDto {
    ConfigValueDto {
        config_key: value.config_key,
        scope_type: value.scope_type.as_str().to_owned(),
        scope_id: value.scope_id,
        value: value.value,
        version: value.version,
        created_at_ms: value.created_at_ms,
        updated_at_ms: value.updated_at_ms,
    }
}

pub(super) fn config_history_entry_dto(entry: ConfigHistoryEntry) -> ConfigHistoryEntryDto {
    ConfigHistoryEntryDto {
        id: entry.id,
        config_key: entry.config_key,
        scope_type: entry.scope_type.as_str().to_owned(),
        scope_id: entry.scope_id,
        old_value: entry.old_value,
        new_value: entry.new_value,
        actor: entry.actor,
        reason: entry.reason,
        created_at_ms: entry.created_at_ms,
    }
}
