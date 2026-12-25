//! System/健康检查 RPC 处理器。

use oc_protocol::{
    HealthResult, InitializeParams, InitializeResult, JsonRpcErrorCode, RequestId, RpcResponse,
    RuntimeStatus,
};
use serde_json::Value;

use crate::SUPPORTED_CAPABILITIES;
use crate::config_system::{ConfigResolver, EffectiveScope, KEY_EXECUTION_ENVIRONMENT};
use crate::constants::error_message;
use crate::store::now_ms;

use super::super::constants::{EXECUTION_ENVIRONMENT_NATIVE, EXECUTION_ENVIRONMENT_SANDBOXED};
use super::super::response::{parse_params, rpc_error, rpc_success, store_error_response};
use super::super::service::CoreService;
use super::super::state::ConnectionState;

impl CoreService {
    pub(in crate::rpc) async fn handle_initialize(
        &self,
        state: &mut ConnectionState,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: InitializeParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        if params.auth_token != self.config.auth_token() {
            return rpc_error(
                id,
                JsonRpcErrorCode::UNAUTHORIZED,
                error_message::INVALID_AUTH_TOKEN,
            );
        }
        if params.protocol_version != self.config.protocol_version() {
            return rpc_error(
                id,
                JsonRpcErrorCode::PROTOCOL_VERSION_MISMATCH,
                error_message::PROTOCOL_VERSION_MISMATCH,
            );
        }
        state.initialized = true;
        let result = InitializeResult {
            protocol_version: self.config.protocol_version().to_owned(),
            server_version: self.config.server_version().to_owned(),
            capabilities: SUPPORTED_CAPABILITIES
                .iter()
                .map(|capability| (*capability).to_owned())
                .collect(),
            server_time_ms: now_ms(),
        };
        rpc_success(id, &result)
    }

    pub(in crate::rpc) async fn handle_health(&self, id: RequestId) -> RpcResponse {
        let session_count = match self.repositories.sessions.session_count().await {
            Ok(count) => count,
            Err(error) => return store_error_response(id, error),
        };
        let scope = EffectiveScope::default();
        let configured = self
            .config_service
            .resolve(KEY_EXECUTION_ENVIRONMENT, &scope)
            .await
            .ok()
            .and_then(|resolved| resolved.value.as_str().map(str::to_owned))
            .unwrap_or_else(|| EXECUTION_ENVIRONMENT_NATIVE.to_owned());
        let sandboxed = configured == EXECUTION_ENVIRONMENT_SANDBOXED
            && self
                .harness
                .environment_resolver
                .resolve(&scope)
                .await
                .is_ok();
        rpc_success(
            id,
            &HealthResult {
                status: RuntimeStatus::Ready,
                database_ready: true,
                session_count,
                sandboxed,
                execution_environment: configured,
            },
        )
    }
}
