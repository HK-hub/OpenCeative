//! CoreService 装配与公共能力。

use std::sync::Arc;

use super::state::CoreInitError;
use crate::config::CoreConfig;
use crate::config_system::{ConfigResolver, ConfigService, DefaultConfigValidator};
use crate::domain::error::StoreError;
use crate::domain::models::CostQuery;
use crate::domain::projection::session_summary::ProjectionRebuildReport;
use crate::domain::repositories::{Projection, Repositories};
use crate::harness::checkpoint::CheckpointManager;
use crate::harness::driver::{TurnCoordinator, TurnError};
use crate::harness::hooks::HOOK_SESSION_END_REASON_SHUTDOWN;
use crate::harness::inbox::{DefaultInboxService, InboxService, InboxServiceDeps};
use crate::harness::mcp::{McpElicitationBroker, McpToolSyncHandle};
use crate::harness::outbox::{
    ConfigChangeNotifier, DefaultOutboxDispatcher, OutboxDispatcher, OutboxHandler,
};
use crate::harness::provider::{CostError, CostSummary};
use crate::harness::session_fork::{
    DefaultSessionForkService, ForkWorkspaceProvisioner, GitForkWorkspaceProvisioner,
    SessionForkDeps, SessionForkService,
};
use crate::harness::settings::{HarnessSettings, SettingsOverrides, SettingsProvider};
use crate::harness::worktree::GitCliWorktree;
use crate::harness::{
    ApprovalBroker, ApprovalGateway, ChatProvider, Harness, RecoveryReport, UnconfiguredProvider,
};
use crate::runtime_config::reload::{ConfigReloadHandler, ReloaderDeps, RuntimeSettingsReloader};
use crate::runtime_config::{
    RuntimeConfig, SettingsReloadReport, SettingsReloadStatus, SettingsReloader,
};
use oc_protocol::ListEventsResult;
use oc_protocol::SessionSummary;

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
    pub(super) mcp_elicitation: Arc<McpElicitationBroker>,
    pub(super) checkpoints: Arc<dyn CheckpointManager>,
    pub(super) inbox: Arc<dyn InboxService>,
    pub(super) fork: Arc<dyn SessionForkService>,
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
        let config_and_outbox =
            build_config_and_outbox(&repositories, &harness, overrides, runtime_baseline)?;
        let elicitation_timeout_ms = harness.current_settings().mcp.elicitation_timeout_ms;
        let mcp_elicitation = Arc::new(McpElicitationBroker::new(
            Arc::clone(&harness.clock),
            elicitation_timeout_ms,
        ));
        let checkpoints = Arc::clone(&harness.checkpoints);
        let (inbox, fork) = build_session_services(&repositories, &harness);
        Ok(Self {
            config,
            harness,
            approvals,
            repositories,
            config_service: config_and_outbox.config_service,
            mcp_sync: Arc::new(tokio::sync::Mutex::new(None)),
            config_changes: config_and_outbox.config_changes,
            outbox: config_and_outbox.outbox,
            settings_reloader: config_and_outbox.reloader,
            mcp_elicitation,
            checkpoints,
            inbox,
            fork,
        })
    }

    /// 执行启动期崩溃恢复：安全终止未完成的 run 并返回报告。
    pub async fn recover_turns(&self) -> Result<RecoveryReport, TurnError> {
        self.harness.turns.recover_turns().await
    }

    /// 关闭启动前已超时的问题组；默认不超时的待回答问题继续保留供会话恢复。
    pub async fn recover_questions(
        &self,
    ) -> Result<usize, crate::harness::question::QuestionError> {
        self.harness.questions.expire_overdue().await
    }

    /// 启动恢复：将未完成的检查点恢复操作标记为 interrupted。
    pub async fn recover_checkpoints(
        &self,
    ) -> Result<u64, crate::harness::checkpoint::CheckpointError> {
        self.checkpoints.recover_interrupted_restores().await
    }

    /// 启动恢复：扫描持久 doorbell 与 pending Inbox，并重新 kick 会话 runner。
    pub async fn recover_pending_wakes(
        &self,
    ) -> Result<crate::harness::SessionRecoveryReport, crate::harness::HarnessError> {
        self.harness.session_runner.recover_pending().await
    }

    /// 供 IPC 事件订阅泵读取游标之后的持久事件页。
    pub(crate) async fn list_events_page(
        &self,
        session_id: &str,
        after_seq: u64,
        limit: u32,
    ) -> Result<ListEventsResult, StoreError> {
        self.repositories
            .events
            .list_events(session_id, after_seq, limit)
            .await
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

    /// 替换终端会话监督器（守护进程模式或测试注入）；返回更新后的服务。
    pub fn with_terminal_supervisor(
        mut self,
        supervisor: Arc<dyn crate::harness::terminal_session::TerminalSessionSupervisor>,
    ) -> Self {
        self.harness.terminal_sessions = supervisor;
        self
    }

    /// 订阅进程内瞬时流式事件（模型/工具增量，不落库）。
    pub(crate) fn subscribe_transient_events(
        &self,
    ) -> tokio::sync::broadcast::Receiver<oc_protocol::TransientEventNotification> {
        self.harness.loop_runtime.transient_events.subscribe()
    }

    /// 按过滤条件返回持久化模型调用账单汇总。
    pub async fn cost_summary(&self, query: CostQuery) -> Result<CostSummary, CostError> {
        self.harness.cost_recorder.summary(query).await
    }

    /// 读取会话摘要投影；检查点缺失或版本过期时从事件日志重建。
    pub async fn session_summary(
        &self,
        session_id: &str,
    ) -> Result<Option<SessionSummary>, StoreError> {
        let projection = &self.repositories.session_summary_projection;
        let current_version = projection.schema_version();
        match self.repositories.session_summaries.get(session_id).await? {
            Some(record) if record.schema_version == current_version => Ok(Some(record.summary)),
            _ => projection.rebuild_session(session_id).await,
        }
    }

    /// 从事件日志重建单个会话的摘要投影。
    pub async fn rebuild_session_summary(
        &self,
        session_id: &str,
    ) -> Result<Option<SessionSummary>, StoreError> {
        self.repositories
            .session_summary_projection
            .rebuild_session(session_id)
            .await
    }

    /// 从事件日志重建全部会话的摘要投影并返回统计。
    pub async fn rebuild_all_session_summaries(
        &self,
    ) -> Result<ProjectionRebuildReport, StoreError> {
        self.repositories
            .session_summary_projection
            .rebuild_all()
            .await
    }

    /// 返回会话摘要投影端口句柄（扩展与测试注入使用）。
    pub fn projection(&self) -> Arc<dyn Projection> {
        Arc::clone(&self.repositories.session_summary_projection)
    }

    /// 刷出并关闭 OpenTelemetry 导出器；未启用 OTel 导出时为无操作。
    pub fn shutdown_telemetry(&self) -> Result<(), crate::harness::OtelError> {
        match &self.harness.telemetry_guard {
            Some(guard) => guard.shutdown(),
            None => Ok(()),
        }
    }

    /// 服务关闭时为当前活跃会话触发 `SessionEnd` Hook。
    ///
    /// 每个监听器/命令仍受当前 Hook 超时与失败策略约束；无活跃会话时为空操作。
    pub async fn shutdown_hooks(&self) {
        self.harness
            .hooks
            .end_active_sessions(HOOK_SESSION_END_REASON_SHUTDOWN)
            .await;
    }
}

struct ConfigAndOutbox {
    config_service: Arc<ConfigService>,
    config_changes: Arc<ConfigChangeNotifier>,
    reloader: Arc<dyn SettingsReloader>,
    outbox: Arc<dyn OutboxDispatcher>,
}

fn build_config_and_outbox(
    repositories: &Repositories,
    harness: &Harness,
    overrides: SettingsOverrides,
    runtime_baseline: Option<RuntimeConfig>,
) -> Result<ConfigAndOutbox, CoreInitError> {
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
            hooks: Arc::clone(&harness.hooks),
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
    Ok(ConfigAndOutbox {
        config_service,
        config_changes,
        reloader,
        outbox,
    })
}

fn build_session_services(
    repositories: &Repositories,
    harness: &Harness,
) -> (Arc<dyn InboxService>, Arc<dyn SessionForkService>) {
    let inbox: Arc<dyn InboxService> = Arc::new(DefaultInboxService::new(InboxServiceDeps {
        repositories: repositories.clone(),
        clock: Arc::clone(&harness.clock),
        settings: Arc::clone(&harness.settings) as Arc<dyn SettingsProvider>,
        scope_resolver: Arc::clone(&harness.loop_runtime.scope_resolver),
        turns: Arc::clone(&harness.turns),
        session_runner: Arc::clone(&harness.session_runner),
    }));
    let worktree_settings: Arc<dyn SettingsProvider> = harness.settings.clone();
    let provisioner: Arc<dyn ForkWorkspaceProvisioner> =
        Arc::new(GitForkWorkspaceProvisioner::new(Arc::new(
            GitCliWorktree::new().with_settings(worktree_settings),
        )));
    let fork: Arc<dyn SessionForkService> =
        Arc::new(DefaultSessionForkService::new(SessionForkDeps {
            repositories: repositories.clone(),
            clock: Arc::clone(&harness.clock),
            ids: Arc::clone(&harness.ids),
            turns: Arc::clone(&harness.turns),
            modes: Arc::clone(&harness.modes),
            agents: Arc::clone(&harness.agents),
            provisioner,
        }));
    (inbox, fork)
}
