//! Core 的 JSON-RPC 请求分发与连接级握手状态。
//!
//! 每个连接拥有独立的 `ConnectionState`；只有成功完成 `initialize` 后，
//! 该连接才能调用其他方法。Token 校验与错误响应必须避免回显敏感输入。

use std::sync::Arc;

use oc_protocol::{
    ApprovalRespondParams, ApprovalRespondResult, ControllerClaimParams, ControllerReleaseParams,
    ControllerTransferParams, CreateSessionParams, HealthResult, InitializeParams,
    InitializeResult, JSON_RPC_VERSION, JsonRpcErrorCode, ListEventsParams, ProjectAddParams,
    ProjectListResult, RequestId, RpcError, RpcRequest, RpcResponse, RuntimeStatus,
    SessionCompactParams, SessionCompactResult, SessionCreateResult, SessionIdParams,
    SessionListResult, TurnCancelParams, TurnCancelResult, TurnStartParams, methods,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::harness::{
    AgentDriver, ApprovalBroker, ApprovalGateway, ChatProvider, Harness, HarnessError,
    HarnessSettings, HarnessSettingsError, UnconfiguredProvider, compact_session,
};
use crate::{
    CoreConfig, CoreConfigError, OS_SANDBOX_AVAILABLE, SUPPORTED_CAPABILITIES, Store, StoreError,
    constants::error_message, store::now_ms,
};

/// 单个本地 IPC 连接的握手状态。
#[derive(Debug, Default, Clone)]
pub struct ConnectionState {
    initialized: bool,
}

/// CoreService 初始化错误，聚合配置与 Harness 设置校验失败。
#[derive(Debug, thiserror::Error)]
pub enum CoreInitError {
    /// CoreConfig 校验失败。
    #[error(transparent)]
    Config(#[from] CoreConfigError),
    /// HarnessSettings 校验失败。
    #[error(transparent)]
    Settings(#[from] HarnessSettingsError),
}

/// Core 的 RPC 服务；可在多个 IPC 连接间克隆共享。
#[derive(Clone)]
pub struct CoreService {
    store: Store,
    config: CoreConfig,
    harness: Harness,
    approvals: Arc<ApprovalBroker>,
}

impl CoreService {
    /// 使用未配置 Provider 的默认 Harness 创建 Core 服务。
    pub fn new(
        store: Store,
        auth_token: impl Into<String>,
        server_version: impl Into<String>,
    ) -> Result<Self, CoreConfigError> {
        Self::with_provider(
            store,
            auth_token,
            server_version,
            Arc::new(UnconfiguredProvider),
        )
    }

    /// 使用指定 Provider 和默认分页/工具策略创建 Core 服务。
    pub fn with_provider(
        store: Store,
        auth_token: impl Into<String>,
        server_version: impl Into<String>,
        provider: Arc<dyn ChatProvider>,
    ) -> Result<Self, CoreConfigError> {
        Self::with_config_and_provider(store, CoreConfig::new(auth_token, server_version), provider)
    }

    /// 使用指定 Provider 与显式 HarnessSettings 创建 Core 服务。
    pub fn with_provider_and_settings(
        store: Store,
        auth_token: impl Into<String>,
        server_version: impl Into<String>,
        provider: Arc<dyn ChatProvider>,
        settings: HarnessSettings,
    ) -> Result<Self, CoreInitError> {
        let config = CoreConfig::new(auth_token, server_version);
        config.validate()?;
        let harness = Harness::with_provider_and_settings(provider, settings)?;
        Ok(Self {
            store,
            config,
            harness,
            approvals: Arc::new(ApprovalBroker::new()),
        })
    }

    /// 使用显式 CoreConfig 与未配置 Provider 创建服务。
    pub fn with_config(store: Store, config: CoreConfig) -> Result<Self, CoreConfigError> {
        Self::with_config_and_provider(store, config, Arc::new(UnconfiguredProvider))
    }

    /// 使用显式 CoreConfig 与指定 Provider 创建服务。
    pub fn with_config_and_provider(
        store: Store,
        config: CoreConfig,
        provider: Arc<dyn ChatProvider>,
    ) -> Result<Self, CoreConfigError> {
        config.validate()?;
        Ok(Self {
            store,
            config,
            harness: Harness::with_provider(provider),
            approvals: Arc::new(ApprovalBroker::new()),
        })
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
            methods::TURN_START => self.handle_turn_start(id, params).await,
            methods::TURN_CANCEL => self.handle_turn_cancel(id, params).await,
            methods::APPROVAL_RESPOND => self.handle_approval_respond(id, params).await,
            methods::SESSION_COMPACT => self.handle_session_compact(id, params).await,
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

    async fn handle_turn_start(&self, id: RequestId, params: Option<Value>) -> RpcResponse {
        let params: TurnStartParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        if let Err(response) = self
            .require_controller(
                id.clone(),
                &params.session_id,
                &params.client_id,
                params.lease_epoch,
            )
            .await
        {
            return *response;
        }

        let (cancel_rx, _turn_guard) = match self.harness.turns.try_start(&params.session_id) {
            Ok(started) => started,
            Err(HarnessError::ActiveTurnExists) => {
                return rpc_error(id, JsonRpcErrorCode::CONFLICT, error_message::TURN_CONFLICT);
            }
            Err(error) => return harness_error_response(id, error),
        };

        let driver = AgentDriver::new(
            self.store.clone(),
            Arc::clone(&self.harness.provider),
            Arc::clone(&self.harness.tools),
            Arc::clone(&self.harness.policy),
            Arc::clone(&self.approvals) as Arc<dyn ApprovalGateway>,
            Arc::clone(&self.harness.settings),
        );
        match driver
            .run_turn(&params.session_id, params.prompt, cancel_rx)
            .await
        {
            Ok(result) => rpc_success(id, &result),
            Err(error) => harness_error_response(id, error),
        }
    }

    async fn handle_turn_cancel(&self, id: RequestId, params: Option<Value>) -> RpcResponse {
        let params: TurnCancelParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        if let Err(response) = self
            .require_controller(
                id.clone(),
                &params.session_id,
                &params.client_id,
                params.lease_epoch,
            )
            .await
        {
            return *response;
        }
        let cancel_requested = self.harness.turns.cancel(&params.session_id);
        rpc_success(id, &TurnCancelResult { cancel_requested })
    }

    async fn handle_approval_respond(&self, id: RequestId, params: Option<Value>) -> RpcResponse {
        let params: ApprovalRespondParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        if let Err(response) = self
            .require_controller(
                id.clone(),
                &params.session_id,
                &params.client_id,
                params.lease_epoch,
            )
            .await
        {
            return *response;
        }
        let resolved =
            self.approvals
                .resolve(&params.session_id, &params.approval_id, params.decision);
        rpc_success(id, &ApprovalRespondResult { resolved })
    }

    async fn handle_session_compact(&self, id: RequestId, params: Option<Value>) -> RpcResponse {
        let params: SessionCompactParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        if let Err(response) = self
            .require_controller(
                id.clone(),
                &params.session_id,
                &params.client_id,
                params.lease_epoch,
            )
            .await
        {
            return *response;
        }
        let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
        match compact_session(
            &self.store,
            self.harness.provider.as_ref(),
            &self.harness.settings,
            &params.session_id,
            params.instructions.as_deref(),
            cancel_rx,
        )
        .await
        {
            Ok(Some(compaction)) => rpc_success(
                id,
                &SessionCompactResult {
                    compacted: true,
                    summary: compaction.summary,
                    tokens_before: compaction.tokens_before,
                    first_kept_message_id: compaction.first_kept_message_id,
                },
            ),
            Ok(None) => rpc_success(
                id,
                &SessionCompactResult {
                    compacted: false,
                    summary: String::new(),
                    tokens_before: 0,
                    first_kept_message_id: None,
                },
            ),
            Err(error) => harness_error_response(id, error),
        }
    }

    async fn require_controller(
        &self,
        id: RequestId,
        session_id: &str,
        client_id: &str,
        lease_epoch: u64,
    ) -> Result<(), Box<RpcResponse>> {
        match self
            .store
            .validate_controller(session_id, client_id, lease_epoch)
            .await
        {
            Ok(true) => Ok(()),
            Ok(false) => Err(Box::new(rpc_error(
                id,
                JsonRpcErrorCode::UNAUTHORIZED,
                error_message::CONTROLLER_REQUIRED,
            ))),
            Err(error) => Err(Box::new(store_error_response(id, error))),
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

fn harness_error_response(id: RequestId, error: HarnessError) -> RpcResponse {
    match error {
        HarnessError::Store(store_error) => store_error_response(id, store_error),
        HarnessError::ProviderNotConfigured
        | HarnessError::Provider(crate::harness::ProviderError::NotConfigured) => rpc_error(
            id,
            JsonRpcErrorCode::PROVIDER_NOT_CONFIGURED,
            error_message::PROVIDER_NOT_CONFIGURED,
        ),
        HarnessError::Provider(_) => {
            tracing::warn!(code = "provider_error", "模型 Provider 调用失败");
            rpc_error(
                id,
                JsonRpcErrorCode::PROVIDER_ERROR,
                error_message::PROVIDER_FAILED,
            )
        }
        HarnessError::ActiveTurnExists => {
            rpc_error(id, JsonRpcErrorCode::CONFLICT, error_message::TURN_CONFLICT)
        }
        other => {
            tracing::warn!(code = other.failure_code(), "Agent turn 执行失败");
            rpc_error(
                id,
                JsonRpcErrorCode::TURN_FAILED,
                error_message::TURN_FAILED,
            )
        }
    }
}
