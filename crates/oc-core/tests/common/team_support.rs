//! Agent Teams 集成测试夹具：手动时钟、可路由 Provider、团队管理器与真实工具注册表。

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use oc_core::Repositories;
use oc_core::harness::team::{TeamRequest, TeamRequestKind, TeamRequestStatus};
use oc_core::harness::tools::{
    CheckInboxTool, PlanApprovalResponseTool, SendMessageTool, ShutdownResponseTool,
    ShutdownTeammateTool, SpawnTeammateTool, SubmitPlanTool, TeamListTool,
};
use oc_core::harness::{
    AgentLoopFactory, AgentLoopFactoryDeps, ApprovalGateway, AutoApprovalGateway, BuiltinToolDeps,
    ChatProvider, ChatResponse, Clock, DefaultSessionRunner, DefaultTeamManager, HarnessSettings,
    HookRegistry, InMemoryTelemetry, InMemoryToolRegistry, LoopRuntime, ManualClock,
    PolicyEvaluator, RulePolicyEvaluator, SessionRunnerDeps, SettingsProvider, TeamManager,
    TeamRuntime, TeamSettings, TelemetrySink, ToolRegistry, TurnRegistry, default_code_rules,
};
use oc_protocol::ApprovalDecision;

use super::subagent_support::{RoutingProvider, wait_until};
use super::{setup_session, temp_root};

pub const NOW_MS: u64 = 1_767_571_200_000;

/// 仅覆盖团队配置的默认 Harness 设置。
pub fn settings_with(team: TeamSettings) -> HarnessSettings {
    HarnessSettings {
        team,
        ..HarnessSettings::default()
    }
}

/// 绑定真实 SQLite、路由 Provider、注入时钟与团队管理器的测试场景。
pub struct TeamCase {
    pub root: PathBuf,
    pub repositories: Repositories,
    pub lead_session_id: String,
    pub manager: Arc<dyn TeamManager>,
    pub turns: Arc<TurnRegistry>,
    pub clock: Arc<ManualClock>,
    pub provider: Arc<RoutingProvider>,
    pub settings: Arc<HarnessSettings>,
    pub tools: Arc<dyn ToolRegistry>,
}

/// 创建启用团队工具、任务工具与共享任务板的测试场景。
pub async fn case_with_routes(
    prefix: &str,
    settings: HarnessSettings,
    routes: Vec<(&str, ChatResponse)>,
) -> TeamCase {
    let root = temp_root(prefix);
    let (repositories, lead_session_id) = setup_session(&root).await;
    let clock = Arc::new(ManualClock::new(NOW_MS));
    let clock_dyn: Arc<dyn Clock> = clock.clone();
    let provider_arc = Arc::new(RoutingProvider::new(routes));
    let provider: Arc<dyn ChatProvider> = provider_arc.clone();
    let turns = Arc::new(TurnRegistry::with_recovery(
        &repositories,
        Arc::clone(&clock_dyn),
    ));
    let policy: Arc<dyn PolicyEvaluator> = Arc::new(RulePolicyEvaluator::new(default_code_rules()));
    let approvals: Arc<dyn ApprovalGateway> =
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow));
    let registry = InMemoryToolRegistry::builtin_code_with_deps(BuiltinToolDeps {
        tasks: Some(Arc::clone(&repositories.tasks)),
        ..BuiltinToolDeps::default()
    });
    let base_tools: Arc<dyn ToolRegistry> = Arc::new(registry.clone());
    let settings = Arc::new(settings);
    let settings_provider: Arc<dyn SettingsProvider> = settings.clone();
    let loop_runtime = Arc::new(LoopRuntime::for_repositories(&provider, &repositories));
    let loop_factory = Arc::new(AgentLoopFactory::new(AgentLoopFactoryDeps {
        runtime: Arc::clone(&loop_runtime),
        repositories: repositories.clone(),
        provider: Arc::clone(&provider),
        policy: Arc::clone(&policy),
        approvals: Arc::clone(&approvals),
        settings: Arc::clone(&settings_provider),
        hooks: Arc::new(HookRegistry::empty()),
        tools: Arc::clone(&base_tools),
    }));
    let telemetry: Arc<dyn TelemetrySink> = Arc::new(InMemoryTelemetry::new());
    let session_runner = Arc::new(DefaultSessionRunner::new(SessionRunnerDeps {
        factory: Arc::clone(&loop_factory),
        turns: Arc::clone(&turns),
        repositories: repositories.clone(),
        scope_resolver: Arc::clone(&loop_runtime.scope_resolver),
        telemetry: Arc::clone(&telemetry),
        clock: Arc::clone(&clock_dyn),
    })) as Arc<dyn oc_core::harness::SessionRunner>;
    let runtime = TeamRuntime {
        repositories: repositories.clone(),
        tools: Arc::clone(&base_tools),
        approvals,
        turns: Arc::clone(&turns),
        settings: settings_provider,
        clock: clock_dyn,
        loop_factory,
        session_runner,
    };
    let manager: Arc<dyn TeamManager> = Arc::new(DefaultTeamManager::new(runtime));
    registry.register(Arc::new(SpawnTeammateTool::new(&manager)));
    registry.register(Arc::new(SendMessageTool::new(&manager)));
    registry.register(Arc::new(CheckInboxTool::new(&manager)));
    registry.register(Arc::new(TeamListTool::new(&manager)));
    registry.register(Arc::new(ShutdownTeammateTool::new(&manager)));
    registry.register(Arc::new(ShutdownResponseTool::new(&manager)));
    registry.register(Arc::new(SubmitPlanTool::new(&manager)));
    registry.register(Arc::new(PlanApprovalResponseTool::new(&manager)));
    let tools: Arc<dyn ToolRegistry> = Arc::new(registry);
    TeamCase {
        root,
        repositories,
        lead_session_id,
        manager,
        turns,
        clock,
        provider: provider_arc,
        settings,
        tools,
    }
}

/// 等待会话消息数达到 `count`。
pub async fn wait_for_message_count(repositories: &Repositories, session_id: &str, count: usize) {
    let repositories = repositories.clone();
    let session_id = session_id.to_owned();
    wait_until(5_000, || {
        let repositories = repositories.clone();
        let session_id = session_id.clone();
        async move {
            repositories
                .messages
                .list_messages(&session_id)
                .await
                .map(|messages| messages.len() >= count)
                .unwrap_or(false)
        }
    })
    .await;
}

/// 等待成员进入指定状态。
pub async fn wait_for_member_status(
    repositories: &Repositories,
    team_id: &str,
    name: &str,
    expected: oc_core::harness::TeamMemberStatus,
) {
    let repositories = repositories.clone();
    let team_id = team_id.to_owned();
    let name = name.to_owned();
    wait_until(5_000, || {
        let repositories = repositories.clone();
        let team_id = team_id.clone();
        let name = name.clone();
        async move {
            repositories
                .team
                .get_member_by_name(&team_id, &name)
                .await
                .ok()
                .flatten()
                .is_some_and(|member| member.status == expected)
        }
    })
    .await;
}

/// 等待指定类别与状态的团队协议请求出现。
pub async fn wait_for_request(
    case: &TeamCase,
    kind: TeamRequestKind,
    status: TeamRequestStatus,
) -> TeamRequest {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let rows = case
            .repositories
            .team_requests
            .list_requests(&case.lead_session_id, 50)
            .await
            .expect("列出团队请求");
        if let Some(row) = rows
            .into_iter()
            .find(|row| row.kind == kind && row.status == status)
        {
            return row;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "等待团队请求超时：kind={kind:?} status={status:?}"
        );
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
}

/// 等待成员注册后返回其会话标识。
pub async fn member_session(case: &TeamCase, name: &str) -> String {
    wait_until(5_000, || {
        let repositories = case.repositories.clone();
        let team_id = case.lead_session_id.clone();
        let name = name.to_owned();
        async move {
            repositories
                .team
                .get_member_by_name(&team_id, &name)
                .await
                .ok()
                .flatten()
                .is_some()
        }
    })
    .await;
    case.repositories
        .team
        .get_member_by_name(&case.lead_session_id, name)
        .await
        .expect("读取成员")
        .expect("成员存在")
        .session_id
}

/// 关闭团队并等待全部 teammate worker 停止（Cancelled 或已优雅 Stopped）。
pub async fn shutdown_and_wait(case: &TeamCase) {
    let _ = case
        .manager
        .shutdown_team(&case.lead_session_id)
        .await
        .expect("关闭团队");
    let repositories = case.repositories.clone();
    let lead_session_id = case.lead_session_id.clone();
    wait_until(5_000, || {
        let repositories = repositories.clone();
        let lead_session_id = lead_session_id.clone();
        async move {
            repositories
                .team
                .list_members(&lead_session_id)
                .await
                .map(|members| members.iter().all(|member| !member.status.is_active()))
                .unwrap_or(false)
        }
    })
    .await;
}

/// 读取会话全部消息。
pub async fn messages_of(case: &TeamCase, session_id: &str) -> Vec<oc_protocol::MessageNode> {
    case.repositories
        .messages
        .list_messages(session_id)
        .await
        .expect("读取消息")
}
