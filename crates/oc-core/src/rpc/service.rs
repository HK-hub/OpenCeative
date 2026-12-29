//! CoreService 装配、公共能力与 JSON-RPC 请求总分发。

use std::sync::Arc;

use super::response::{rpc_error, store_error_response};
use super::state::{ConnectionState, CoreInitError};
use crate::config::CoreConfig;
use crate::config_system::{ConfigResolver, ConfigService, DefaultConfigValidator};
use crate::constants::error_message;
use crate::domain::models::{CostQuery, OutboxEvent};
use crate::domain::repositories::Repositories;
use crate::harness::background::BackgroundError;
use crate::harness::cron::CronScheduler;
use crate::harness::driver::{TurnCoordinator, TurnError};
use crate::harness::mcp::{
    DefaultMcpClientManager, McpClientManager, McpError, McpServerConfig, McpToolSyncHandle,
    McpToolSyncService, RmcpSessionFactory,
};
use crate::harness::outbox::{
    ConfigChangeNotifier, DefaultOutboxDispatcher, OutboxDispatchReport, OutboxDispatcher,
    OutboxError, OutboxHandler,
};
use crate::harness::provider::{CostError, CostSummary};
use crate::harness::settings::{HarnessSettings, SettingsOverrides};
use crate::harness::tools::{ToolRegistry, register_mcp_resource_tools};
use crate::harness::{
    ApprovalBroker, ApprovalGateway, ChatProvider, Harness, RecoveryReport, UnconfiguredProvider,
};
use crate::runtime_config::reload::{ConfigReloadHandler, ReloaderDeps, RuntimeSettingsReloader};
use crate::runtime_config::{
    RuntimeConfig, SettingsReloadReport, SettingsReloadStatus, SettingsReloader,
};
use oc_protocol::{
    JSON_RPC_VERSION, JsonRpcErrorCode, RequestId, RpcRequest, RpcResponse, methods,
};

/// Core 的 RPC 服务；可在多个 IPC 连接间克隆共享。
#[derive(Clone)]
pub struct CoreService {
    pub(super) config: CoreConfig,
    pub(super) harness: Harness,
    pub(super) approvals: Arc<ApprovalBroker>,
    pub(super) repositories: Repositories,
    pub(super) config_service: Arc<ConfigService>,
    pub(super) mcp_sync: Arc<tokio::sync::Mutex<Option<McpToolSyncHandle>>>,
    pub(super) config_changes: Arc<ConfigChangeNotifier>,
    pub(super) outbox: Arc<dyn OutboxDispatcher>,
    pub(super) settings_reloader: Arc<dyn SettingsReloader>,
}

struct ServiceBootstrap {
    settings: HarnessSettings,
    overrides: SettingsOverrides,
    runtime_baseline: Option<RuntimeConfig>,
}

impl CoreService {
    /// 使用未配置 Provider 的默认 Harness 创建 Core 服务。
    pub fn new(
        repositories: Repositories,
        auth_token: impl Into<String>,
        server_version: impl Into<String>,
    ) -> Result<Self, CoreInitError> {
        Self::with_provider(
            repositories,
            auth_token,
            server_version,
            Arc::new(UnconfiguredProvider),
        )
    }

    /// 使用指定 Provider 和默认分页/工具策略创建 Core 服务。
    pub fn with_provider(
        repositories: Repositories,
        auth_token: impl Into<String>,
        server_version: impl Into<String>,
        provider: Arc<dyn ChatProvider>,
    ) -> Result<Self, CoreInitError> {
        let config = CoreConfig::new(auth_token, server_version);
        Self::with_config_and_provider(repositories, config, provider)
    }

    /// 使用指定 Provider 与显式 HarnessSettings 创建 Core 服务。
    pub fn with_provider_and_settings(
        repositories: Repositories,
        auth_token: impl Into<String>,
        server_version: impl Into<String>,
        provider: Arc<dyn ChatProvider>,
        settings: HarnessSettings,
    ) -> Result<Self, CoreInitError> {
        let config = CoreConfig::new(auth_token, server_version);
        Self::build(
            repositories,
            config,
            provider,
            ServiceBootstrap {
                settings,
                overrides: SettingsOverrides::new(),
                runtime_baseline: None,
            },
        )
    }

    /// 使用启动期运行时配置与覆盖创建服务；运行时配置作为重启项检测基线。
    pub fn with_provider_and_runtime_config(
        repositories: Repositories,
        config: CoreConfig,
        provider: Arc<dyn ChatProvider>,
        runtime: RuntimeConfig,
        overrides: SettingsOverrides,
    ) -> Result<Self, CoreInitError> {
        let settings = runtime.settings.clone();
        Self::build(
            repositories,
            config,
            provider,
            ServiceBootstrap {
                settings,
                overrides,
                runtime_baseline: Some(runtime),
            },
        )
    }

    /// 使用显式 CoreConfig 与未配置 Provider 创建服务。
    pub fn with_config(
        repositories: Repositories,
        config: CoreConfig,
    ) -> Result<Self, CoreInitError> {
        Self::with_config_and_provider(repositories, config, Arc::new(UnconfiguredProvider))
    }

    /// 使用显式 CoreConfig 与指定 Provider 创建服务。
    pub fn with_config_and_provider(
        repositories: Repositories,
        config: CoreConfig,
        provider: Arc<dyn ChatProvider>,
    ) -> Result<Self, CoreInitError> {
        Self::build(
            repositories,
            config,
            provider,
            ServiceBootstrap {
                settings: HarnessSettings::default(),
                overrides: SettingsOverrides::new(),
                runtime_baseline: None,
            },
        )
    }

    fn build(
        repositories: Repositories,
        config: CoreConfig,
        provider: Arc<dyn ChatProvider>,
        bootstrap: ServiceBootstrap,
    ) -> Result<Self, CoreInitError> {
        config.validate()?;
        let ServiceBootstrap {
            mut settings,
            overrides,
            runtime_baseline,
        } = bootstrap;
        overrides.apply(&mut settings);
        let approvals = Arc::new(ApprovalBroker::new());
        let harness = Harness::new(
            &repositories,
            provider,
            settings,
            Arc::clone(&approvals) as Arc<dyn ApprovalGateway>,
        )?;
        let config_service = Arc::new(ConfigService::new(
            repositories.configs.clone(),
            Arc::new(DefaultConfigValidator),
        ));
        let config_changes = Arc::new(ConfigChangeNotifier::new());
        let resolver: Arc<dyn ConfigResolver> = config_service.clone();
        let reloader: Arc<dyn SettingsReloader> =
            Arc::new(RuntimeSettingsReloader::new(ReloaderDeps {
                resolver,
                settings: Arc::clone(&harness.settings),
                clock: Arc::clone(&harness.clock),
                telemetry: Arc::clone(&harness.telemetry),
                overrides,
                baseline: runtime_baseline,
            }));
        let reload_handler: Arc<dyn OutboxHandler> =
            Arc::new(ConfigReloadHandler::new(Arc::clone(&reloader)));
        let outbox_settings = harness.current_settings().outbox;
        let outbox: Arc<dyn OutboxDispatcher> = Arc::new(DefaultOutboxDispatcher::new(
            repositories.outbox.clone(),
            outbox_settings,
            Arc::clone(&harness.clock),
            Arc::clone(&harness.telemetry),
            // 先完成设置发布再广播，确保订阅者收到 config.changed 后读取到新代际。
            vec![reload_handler, config_changes.clone()],
        )?);
        Ok(Self {
            config,
            harness,
            approvals,
            repositories,
            config_service,
            mcp_sync: Arc::new(tokio::sync::Mutex::new(None)),
            config_changes,
            outbox,
            settings_reloader: reloader,
        })
    }

    /// 执行启动期崩溃恢复：安全终止未完成的 run 并返回报告。
    pub async fn recover_turns(&self) -> Result<RecoveryReport, TurnError> {
        self.harness.turns.recover_turns().await
    }

    /// 执行启动期后台任务恢复：把上次进程遗留的 `running` 记录标记为 `interrupted`。
    ///
    /// 返回被标记的中断任务数量；不重新附着原进程，也不补投完成通知。
    pub async fn recover_background_tasks(&self) -> Result<u64, BackgroundError> {
        self.harness.background.recover_interrupted().await
    }

    /// 返回启动 Cron 调度 worker 所需的调度器句柄。
    pub fn cron_scheduler(&self) -> Arc<dyn CronScheduler> {
        Arc::clone(&self.harness.cron)
    }

    /// 订阅经 Outbox 投递的配置变更事件（进程内有界广播，不改变对外 RPC 协议）。
    pub fn subscribe_config_changes(&self) -> tokio::sync::broadcast::Receiver<OutboxEvent> {
        self.config_changes.subscribe()
    }

    /// 手动触发一次运行期设置重载（与 Outbox `config.changed` 自动重载同一路径）。
    pub async fn reload_settings(&self) -> Result<SettingsReloadReport, crate::RuntimeConfigError> {
        self.settings_reloader.reload().await
    }

    /// 返回最近一次配置热加载状态。
    pub fn settings_reload_status(&self) -> SettingsReloadStatus {
        self.settings_reloader.status()
    }

    /// 返回当前生效设置快照。
    pub fn current_settings(&self) -> Arc<HarnessSettings> {
        self.harness.current_settings()
    }

    /// 执行一轮 Outbox 批处理（供测试、运维命令或兼容性验证手动触发）。
    pub async fn dispatch_outbox_once(&self) -> Result<OutboxDispatchReport, OutboxError> {
        self.outbox.dispatch_once().await
    }

    /// 返回 Outbox 分发器句柄（CLI worker 与扩展注册处理器使用）。
    pub fn outbox_dispatcher(&self) -> Arc<dyn OutboxDispatcher> {
        Arc::clone(&self.outbox)
    }

    /// 注册额外的 Outbox 主题处理器；处理器必须幂等。
    pub fn register_outbox_handler(&self, handler: Arc<dyn OutboxHandler>) {
        self.outbox.register_handler(handler);
    }

    /// 按过滤条件返回持久化模型调用账单汇总。
    pub async fn cost_summary(&self, query: CostQuery) -> Result<CostSummary, CostError> {
        self.harness.cost_recorder.summary(query).await
    }

    /// 将给定 MCP 管理器发现的工具注册到统一工具注册表，并注册资源/提示词工具。
    ///
    /// `mcp.auto_refresh=true` 时启动目录变化同步任务，返回注册的 MCP 工具全名。
    pub async fn attach_mcp_tools(
        &self,
        manager: Arc<dyn McpClientManager>,
        servers: &[String],
    ) -> Result<Vec<String>, McpError> {
        let tools: Arc<dyn ToolRegistry> = Arc::clone(&self.harness.tools);
        let sync = Arc::new(McpToolSyncService::new(
            Arc::clone(&manager),
            tools,
            servers.to_vec(),
        ));
        let names = sync.register_initial().await?;
        register_mcp_resource_tools(self.harness.tools.as_ref(), manager);
        let handle = self
            .harness
            .current_settings()
            .mcp
            .auto_refresh
            .then(|| sync.spawn());
        let previous = {
            let mut slot = self.mcp_sync.lock().await;
            let previous = slot.take();
            *slot = handle;
            previous
        };
        if let Some(previous) = previous {
            previous.shutdown().await;
        }
        Ok(names)
    }

    /// 停止 MCP 目录同步任务（CLI 关闭前或测试收尾调用）。
    pub async fn shutdown_mcp(&self) {
        let handle = self.mcp_sync.lock().await.take();
        if let Some(handle) = handle {
            handle.shutdown().await;
        }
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
        let settings = self.harness.current_settings().mcp.clone();
        let manager: Arc<dyn McpClientManager> = Arc::new(
            DefaultMcpClientManager::new(
                enabled,
                Arc::new(
                    RmcpSessionFactory::builtin(
                        "opencreative-core",
                        self.config.server_version().to_owned(),
                    )
                    .with_settings(settings.clone()),
                ),
            )?
            .with_settings(settings),
        );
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
        self.dispatch(state, request).await
    }

    async fn dispatch(&self, state: &mut ConnectionState, request: RpcRequest) -> RpcResponse {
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
            methods::RUNTIME_COST => self.handle_cost(id, params).await,
            _ => rpc_error(
                id,
                JsonRpcErrorCode::METHOD_NOT_FOUND,
                error_message::UNKNOWN_METHOD,
            ),
        }
    }

    pub(super) async fn require_controller(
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
