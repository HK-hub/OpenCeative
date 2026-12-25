//! Core 的 JSON-RPC 请求分发与连接级握手状态。
//!
//! 每个连接拥有独立的 `ConnectionState`；只有成功完成 `initialize` 后，
//! 该连接才能调用其他方法。所有数据访问均通过仓储接口完成，
//! 不直接触碰 SQL 或具体存储实现。

use std::sync::Arc;

use oc_protocol::{
    ApprovalRespondParams, ApprovalRespondResult, ConfigDefinitionDto, ConfigGetParams,
    ConfigHistoryEntryDto, ConfigHistoryParams, ConfigHistoryResult, ConfigListParams,
    ConfigListResult, ConfigResolvedDto, ConfigSetParams, ConfigUnsetParams, ConfigUnsetResult,
    ConfigValueDto, ControllerClaimParams, ControllerReleaseParams, ControllerTransferParams,
    CreateSessionParams, HealthResult, InitializeParams, InitializeResult, JSON_RPC_VERSION,
    JsonRpcErrorCode, ListEventsParams, ProjectAddParams, ProjectListResult, RequestId, RpcError,
    RpcRequest, RpcResponse, RuntimeStatus, SessionCompactParams, SessionCompactResult,
    SessionCreateResult, SessionIdParams, SessionListResult, TurnCancelParams, TurnCancelResult,
    TurnStartParams, methods,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::config_system::{
    ConfigError, ConfigFilter, ConfigResolver, ConfigScopeType, ConfigService, ConfigWrite,
    DefaultConfigValidator, EffectiveScope, KEY_EXECUTION_ENVIRONMENT,
};
use crate::domain::models::ApprovalResolution;
use crate::domain::repositories::Repositories;
use crate::harness::compaction::{CompactionPolicy, CompactionRequest};
use crate::harness::driver::{StateMachineAgentLoop, TurnCoordinator, TurnError};
use crate::harness::mcp::{
    DefaultMcpClientManager, McpClientManager, McpError, McpServerConfig, RmcpSessionFactory,
    register_mcp_tools,
};
use crate::harness::{
    ApprovalBroker, ApprovalGateway, ChatProvider, Harness, HarnessError, HarnessSettings,
    HarnessSettingsError, ProviderError, UnconfiguredProvider,
};
use crate::{
    CoreConfig, CoreConfigError, SUPPORTED_CAPABILITIES, Store, StoreError,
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
    config: CoreConfig,
    harness: Harness,
    approvals: Arc<ApprovalBroker>,
    repositories: Repositories,
    config_service: Arc<ConfigService>,
}

impl CoreService {
    /// 使用未配置 Provider 的默认 Harness 创建 Core 服务。
    pub fn new(
        store: Store,
        auth_token: impl Into<String>,
        server_version: impl Into<String>,
    ) -> Result<Self, CoreInitError> {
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
    ) -> Result<Self, CoreInitError> {
        let config = CoreConfig::new(auth_token, server_version);
        Self::with_config_and_provider(store, config, provider)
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
        Self::build(store, config, provider, settings)
    }

    /// 使用显式 CoreConfig 与未配置 Provider 创建服务。
    pub fn with_config(store: Store, config: CoreConfig) -> Result<Self, CoreInitError> {
        Self::with_config_and_provider(store, config, Arc::new(UnconfiguredProvider))
    }

    /// 使用显式 CoreConfig 与指定 Provider 创建服务。
    pub fn with_config_and_provider(
        store: Store,
        config: CoreConfig,
        provider: Arc<dyn ChatProvider>,
    ) -> Result<Self, CoreInitError> {
        Self::build(store, config, provider, HarnessSettings::default())
    }

    fn build(
        store: Store,
        config: CoreConfig,
        provider: Arc<dyn ChatProvider>,
        settings: HarnessSettings,
    ) -> Result<Self, CoreInitError> {
        config.validate()?;
        let approvals = Arc::new(ApprovalBroker::new());
        let harness = Harness::new(
            &store,
            provider,
            settings,
            Arc::clone(&approvals) as Arc<dyn ApprovalGateway>,
        )?;
        let repositories = store.repositories().clone();
        let config_service = Arc::new(ConfigService::new(
            Arc::new(store),
            Arc::new(DefaultConfigValidator),
        ));
        Ok(Self {
            config,
            harness,
            approvals,
            repositories,
            config_service,
        })
    }

    /// 执行启动期崩溃恢复：安全终止未完成的 run 并返回报告。
    pub async fn recover_turns(&self) -> Result<crate::harness::RecoveryReport, TurnError> {
        self.harness.turns.recover_turns().await
    }

    /// 将给定 MCP 管理器发现的工具注册到统一工具注册表。
    pub async fn attach_mcp_tools(
        &self,
        manager: Arc<dyn McpClientManager>,
        servers: &[String],
    ) -> Result<Vec<String>, McpError> {
        register_mcp_tools(self.harness.tools.as_ref(), manager, servers).await
    }

    /// 按数据库配置启动 MCP stdio 服务器并注册其工具。
    pub async fn attach_configured_mcp_tools(
        &self,
        servers: &[McpServerConfig],
    ) -> Result<Vec<String>, McpError> {
        let enabled: Vec<McpServerConfig> = servers
            .iter()
            .filter(|server| server.enabled)
            .cloned()
            .collect();
        if enabled.is_empty() {
            return Ok(Vec::new());
        }
        let names: Vec<String> = enabled.iter().map(|server| server.name.clone()).collect();
        let manager: Arc<dyn McpClientManager> = Arc::new(DefaultMcpClientManager::new(
            enabled,
            Arc::new(RmcpSessionFactory::builtin(
                "opencreative-core",
                self.config.server_version().to_owned(),
            )),
        )?);
        self.attach_mcp_tools(manager, &names).await
    }

    /// 处理一条 JSON-RPC 请求并返回响应。
    pub async fn handle(&self, state: &mut ConnectionState, request: RpcRequest) -> RpcResponse {
        let id = request.id.clone();
        if request.jsonrpc != JSON_RPC_VERSION {
            return rpc_error(
                id,
                JsonRpcErrorCode::INVALID_REQUEST,
                error_message::INVALID_JSON_RPC_VERSION,
            );
        }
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
            methods::CONFIG_LIST => self.handle_config_list(id, params).await,
            methods::CONFIG_GET => self.handle_config_get(id, params).await,
            methods::CONFIG_SET => self.handle_config_set(id, params).await,
            methods::CONFIG_UNSET => self.handle_config_unset(id, params).await,
            methods::CONFIG_HISTORY => self.handle_config_history(id, params).await,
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
            .unwrap_or_else(|| "native".to_owned());
        let sandboxed = configured == "sandboxed"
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

    async fn handle_project_add(&self, id: RequestId, params: Option<Value>) -> RpcResponse {
        let params: ProjectAddParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self
            .repositories
            .projects
            .add_project(params.path, params.name)
            .await
        {
            Ok(project) => rpc_success(id, &project),
            Err(error) => store_error_response(id, error),
        }
    }

    async fn handle_project_list(&self, id: RequestId) -> RpcResponse {
        match self.repositories.projects.list_projects().await {
            Ok(projects) => rpc_success(id, &ProjectListResult { projects }),
            Err(error) => store_error_response(id, error),
        }
    }

    async fn handle_session_create(&self, id: RequestId, params: Option<Value>) -> RpcResponse {
        let params: CreateSessionParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self.repositories.sessions.create_session(params).await {
            Ok(session) => rpc_success(id, &SessionCreateResult { session }),
            Err(error) => store_error_response(id, error),
        }
    }

    async fn handle_session_get(&self, id: RequestId, params: Option<Value>) -> RpcResponse {
        let params: SessionIdParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self
            .repositories
            .sessions
            .get_session(&params.session_id)
            .await
        {
            Ok(Some(session)) => rpc_success(id, &session),
            Ok(None) => rpc_error(id, JsonRpcErrorCode::NOT_FOUND, error_message::NOT_FOUND),
            Err(error) => store_error_response(id, error),
        }
    }

    async fn handle_session_list(&self, id: RequestId) -> RpcResponse {
        match self.repositories.sessions.list_sessions().await {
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
            .repositories
            .controllers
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
            .repositories
            .controllers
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
            .repositories
            .controllers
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
            .repositories
            .events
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
        let driver = StateMachineAgentLoop::from_harness(&self.harness);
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
        if !self
            .approvals
            .can_resolve(&params.session_id, &params.approval_id, params.lease_epoch)
        {
            return rpc_success(id, &ApprovalRespondResult { resolved: false });
        }
        let decision_label = match params.decision {
            oc_protocol::ApprovalDecision::Allow => "allow",
            oc_protocol::ApprovalDecision::Deny => "deny",
        };
        let resolution = match self
            .repositories
            .approvals
            .resolve(
                &params.session_id,
                &params.approval_id,
                decision_label,
                now_ms(),
            )
            .await
        {
            Ok(resolution) => resolution,
            Err(error) => return store_error_response(id, error),
        };
        let resolved = matches!(resolution, ApprovalResolution::Resolved)
            && self.approvals.resolve(
                &params.session_id,
                &params.approval_id,
                params.lease_epoch,
                params.decision,
            );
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
        let settings = &self.harness.settings;
        let request = CompactionRequest {
            session_id: params.session_id,
            instructions: params.instructions,
            policy: CompactionPolicy {
                system_prompt: settings.system_prompt.clone(),
                model: settings.default_model.clone(),
                keep_recent_tokens: settings.keep_recent_tokens,
                max_input_chars: settings.max_compaction_input_chars,
                tools: self.harness.tools.definitions(),
            },
        };
        match self.harness.compaction.compact(request, cancel_rx).await {
            Ok(Some(outcome)) => rpc_success(
                id,
                &SessionCompactResult {
                    compacted: true,
                    summary: outcome.compaction.summary,
                    tokens_before: outcome.tokens_before,
                    first_kept_message_id: outcome.compaction.first_kept_message_id,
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
            Err(error) => harness_error_response(id, HarnessError::Compaction(error)),
        }
    }

    async fn handle_config_list(&self, id: RequestId, params: Option<Value>) -> RpcResponse {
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

    async fn handle_config_get(&self, id: RequestId, params: Option<Value>) -> RpcResponse {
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

    async fn handle_config_set(&self, id: RequestId, params: Option<Value>) -> RpcResponse {
        let params: ConfigSetParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        let Some(scope_type) = ConfigScopeType::parse(&params.scope_type) else {
            return rpc_error(
                id,
                JsonRpcErrorCode::INVALID_PARAMS,
                format!("未知配置作用域类型：{}", params.scope_type),
            );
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

    async fn handle_config_unset(&self, id: RequestId, params: Option<Value>) -> RpcResponse {
        let params: ConfigUnsetParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        let Some(scope_type) = ConfigScopeType::parse(&params.scope_type) else {
            return rpc_error(
                id,
                JsonRpcErrorCode::INVALID_PARAMS,
                format!("未知配置作用域类型：{}", params.scope_type),
            );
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

    async fn handle_config_history(&self, id: RequestId, params: Option<Value>) -> RpcResponse {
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

    async fn require_controller(
        &self,
        id: RequestId,
        session_id: &str,
        client_id: &str,
        lease_epoch: u64,
    ) -> Result<(), Box<RpcResponse>> {
        match self
            .repositories
            .controllers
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
        | HarnessError::Provider(ProviderError::NotConfigured) => rpc_error(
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

fn config_definition_dto(
    definition: crate::config_system::ConfigDefinition,
) -> ConfigDefinitionDto {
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

fn config_value_dto(value: crate::config_system::ConfigValue) -> ConfigValueDto {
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

fn config_history_entry_dto(
    entry: crate::config_system::ConfigHistoryEntry,
) -> ConfigHistoryEntryDto {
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

fn config_error_response(id: RequestId, error: ConfigError) -> RpcResponse {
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
            tracing::error!(error = %message, "config store operation failed");
            rpc_error(
                id,
                JsonRpcErrorCode::INTERNAL_ERROR,
                error_message::INTERNAL_ERROR,
            )
        }
    }
}
