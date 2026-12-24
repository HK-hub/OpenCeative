//! Core 的 JSON-RPC 请求分发与连接级握手状态。
//!
//! 每个连接拥有独立的 `ConnectionState`；只有成功完成 `initialize` 后，
//! 该连接才能调用其他方法。Token 校验与错误响应必须避免回显敏感输入。

use oc_protocol::{
    ControllerClaimParams, ControllerReleaseParams, ControllerTransferParams, CreateSessionParams,
    HealthResult, InitializeParams, InitializeResult, JSON_RPC_VERSION, JsonRpcErrorCode,
    ListEventsParams, ProjectAddParams, ProjectListResult, RequestId, RpcError, RpcRequest,
    RpcResponse, RuntimeStatus, SessionCreateResult, SessionIdParams, SessionListResult, methods,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::{
    CoreConfig, CoreConfigError, OS_SANDBOX_AVAILABLE, SUPPORTED_CAPABILITIES, Store, StoreError,
    constants::error_message, store::now_ms,
};

/// 单个本地 IPC 连接的握手状态。
#[derive(Debug, Default, Clone)]
pub struct ConnectionState {
    initialized: bool,
}

/// Core 的 RPC 服务；可在多个 IPC 连接间克隆共享。
#[derive(Clone)]
pub struct CoreService {
    store: Store,
    config: CoreConfig,
}

impl CoreService {
    /// 使用默认分页配置创建 Core 服务，并校验认证 Token 与版本非空。
    pub fn new(
        store: Store,
        auth_token: impl Into<String>,
        server_version: impl Into<String>,
    ) -> Result<Self, CoreConfigError> {
        Self::with_config(store, CoreConfig::new(auth_token, server_version))
    }

    /// 使用显式 CoreConfig 创建服务。
    pub fn with_config(store: Store, config: CoreConfig) -> Result<Self, CoreConfigError> {
        config.validate()?;
        Ok(Self { store, config })
    }

    /// 处理一条 JSON-RPC 请求并返回响应。
    ///
    /// 该方法不执行传输层读写；调用方负责维护每个连接的 `ConnectionState`
    /// 并按顺序复用同一状态。
    pub async fn handle(&self, state: &mut ConnectionState, request: RpcRequest) -> RpcResponse {
        let id = request.id.clone();
        if request.jsonrpc != JSON_RPC_VERSION {
            return rpc_error(
                id,
                JsonRpcErrorCode::INVALID_REQUEST,
                error_message::INVALID_JSON_RPC_VERSION,
            );
        }

        // 未完成握手的连接只能调用 initialize，避免未认证客户端访问本地数据。
        if request.method != methods::INITIALIZE && !state.initialized {
            return rpc_error(
                id,
                JsonRpcErrorCode::UNAUTHORIZED,
                error_message::NOT_INITIALIZED,
            );
        }

        let RpcRequest {
            id, method, params, ..
        } = request;

        match method.as_str() {
            methods::INITIALIZE => self.handle_initialize(state, id, params).await,
            methods::RUNTIME_HEALTH => self.handle_health(id).await,
            methods::PROJECT_ADD => self.handle_project_add(id, params).await,
            methods::PROJECT_LIST => self.handle_project_list(id).await,
            methods::SESSION_CREATE => self.handle_session_create(id, params).await,
            methods::SESSION_GET => self.handle_session_get(id, params).await,
            methods::SESSION_LIST => self.handle_session_list(id).await,
            methods::SESSION_CONTROLLER_CLAIM => self.handle_controller_claim(id, params).await,
            methods::SESSION_CONTROLLER_RELEASE => self.handle_controller_release(id, params).await,
            methods::SESSION_CONTROLLER_TRANSFER => {
                self.handle_controller_transfer(id, params).await
            }
            methods::EVENT_LIST => self.handle_event_list(id, params).await,
            _ => rpc_error(
                id,
                JsonRpcErrorCode::METHOD_NOT_FOUND,
                error_message::UNKNOWN_METHOD,
            ),
        }
    }

    async fn handle_initialize(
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

    async fn handle_health(&self, id: RequestId) -> RpcResponse {
        match self.store.session_count().await {
            Ok(session_count) => rpc_success(
                id,
                &HealthResult {
                    status: RuntimeStatus::Ready,
                    database_ready: true,
                    session_count,
                    sandboxed: OS_SANDBOX_AVAILABLE,
                },
            ),
            Err(error) => store_error_response(id, error),
        }
    }

    async fn handle_project_add(&self, id: RequestId, params: Option<Value>) -> RpcResponse {
        let params: ProjectAddParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self.store.add_project(params.path, params.name).await {
            Ok(project) => rpc_success(id, &project),
            Err(error) => store_error_response(id, error),
        }
    }

    async fn handle_project_list(&self, id: RequestId) -> RpcResponse {
        match self.store.list_projects().await {
            Ok(projects) => rpc_success(id, &ProjectListResult { projects }),
            Err(error) => store_error_response(id, error),
        }
    }

    async fn handle_session_create(&self, id: RequestId, params: Option<Value>) -> RpcResponse {
        let params: CreateSessionParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self.store.create_session(params).await {
            Ok(session) => rpc_success(id, &SessionCreateResult { session }),
            Err(error) => store_error_response(id, error),
        }
    }

    async fn handle_session_get(&self, id: RequestId, params: Option<Value>) -> RpcResponse {
        let params: SessionIdParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self.store.get_session(&params.session_id).await {
            Ok(Some(session)) => rpc_success(id, &session),
            Ok(None) => rpc_error(id, JsonRpcErrorCode::NOT_FOUND, error_message::NOT_FOUND),
            Err(error) => store_error_response(id, error),
        }
    }

    async fn handle_session_list(&self, id: RequestId) -> RpcResponse {
        match self.store.list_sessions().await {
            Ok(sessions) => rpc_success(id, &SessionListResult { sessions }),
            Err(error) => store_error_response(id, error),
        }
    }

    async fn handle_controller_claim(&self, id: RequestId, params: Option<Value>) -> RpcResponse {
        let params: ControllerClaimParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self
            .store
            .claim_controller(&params.session_id, &params.client_id)
            .await
        {
            Ok(result) => rpc_success(id, &result),
            Err(error) => store_error_response(id, error),
        }
    }

    async fn handle_controller_release(&self, id: RequestId, params: Option<Value>) -> RpcResponse {
        let params: ControllerReleaseParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self
            .store
            .release_controller(&params.session_id, &params.client_id, params.lease_epoch)
            .await
        {
            Ok(result) => rpc_success(id, &result),
            Err(error) => store_error_response(id, error),
        }
    }

    async fn handle_controller_transfer(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: ControllerTransferParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self
            .store
            .transfer_controller(
                &params.session_id,
                &params.from_client_id,
                &params.to_client_id,
                params.lease_epoch,
            )
            .await
        {
            Ok(result) => rpc_success(id, &result),
            Err(error) => store_error_response(id, error),
        }
    }

    async fn handle_event_list(&self, id: RequestId, params: Option<Value>) -> RpcResponse {
        let params: ListEventsParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        let limit = params
            .limit
            .unwrap_or(self.config.default_event_page_limit())
            .clamp(1, self.config.max_event_page_limit());
        match self
            .store
            .list_events(&params.session_id, params.after_seq, limit)
            .await
        {
            Ok(result) => rpc_success(id, &result),
            Err(error) => store_error_response(id, error),
        }
    }
}

fn parse_params<T: DeserializeOwned>(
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

fn rpc_success<T: Serialize>(id: RequestId, result: &T) -> RpcResponse {
    RpcResponse::success(id.clone(), result).unwrap_or_else(|error| {
        rpc_error(
            id,
            JsonRpcErrorCode::INTERNAL_ERROR,
            format!("{}：{error}", error_message::RESULT_SERIALIZATION_FAILED),
        )
    })
}

fn rpc_error(id: RequestId, code: i32, message: impl Into<String>) -> RpcResponse {
    RpcResponse::error(id, RpcError::new(code, message))
}

fn store_error_response(id: RequestId, error: StoreError) -> RpcResponse {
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
            // 内部存储错误只写入本地诊断日志，不把 SQL / 路径细节返回给客户端。
            tracing::error!(error = %internal, "store operation failed");
            rpc_error(
                id,
                JsonRpcErrorCode::INTERNAL_ERROR,
                error_message::INTERNAL_ERROR,
            )
        }
    }
}
