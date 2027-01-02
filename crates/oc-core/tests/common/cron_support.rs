//! Cron 集成测试夹具：可推进时钟、可控 Provider、调度器装配与多会话辅助。

use std::sync::Arc;

use oc_core::Repositories;
use oc_core::harness::{
    AgentLoopFactory, AgentLoopFactoryDeps, AutoApprovalGateway, ChatProvider, ChatResponse, Clock,
    CronCreateRequest, CronRuntime, CronSchedule, CronScheduler, CronSettings,
    DefaultCronScheduler, DefaultSessionRunner, HarnessSettings, HookRegistry, InMemoryTelemetry,
    InMemoryToolRegistry, LoopRuntime, ManualClock, MockProvider, RulePolicyEvaluator,
    SessionRunnerDeps, TelemetrySink, TurnRegistry, default_code_rules,
};
use oc_protocol::{ApprovalDecision, CreateSessionParams};

use super::{setup_session, temp_root};

/// 2026-01-05T00:00:00Z（周一）。
pub const NOW_MS: u64 = 1_767_571_200_000;
pub const MINUTE_MS: u64 = 60_000;
pub const DAY_MS: u64 = 86_400_000;
pub const CRON_EVERY_MINUTE: &str = "* * * * *";

/// 绑定一套内存/文件测试库、固定时钟与调度器的测试场景。
pub struct CronCase {
    pub repositories: Repositories,
    pub session_id: String,
    pub clock: Arc<ManualClock>,
    pub turns: Arc<TurnRegistry>,
    pub scheduler: Arc<dyn CronScheduler>,
}

/// 以脚本化响应创建测试场景。
pub async fn case_with_responses(
    prefix: &str,
    settings: HarnessSettings,
    responses: Vec<ChatResponse>,
) -> CronCase {
    let provider: Arc<dyn ChatProvider> = Arc::new(MockProvider::new(responses));
    case_with_provider(prefix, settings, provider).await
}

/// 以自定义 Provider 创建测试场景（用于失败/阻塞等路径）。
pub async fn case_with_provider(
    prefix: &str,
    settings: HarnessSettings,
    provider: Arc<dyn ChatProvider>,
) -> CronCase {
    let root = temp_root(prefix);
    let (repositories, session_id) = setup_session(&root).await;
    let clock = Arc::new(ManualClock::new(NOW_MS));
    let (scheduler, turns) = build_scheduler(&repositories, provider, settings, Arc::clone(&clock));
    CronCase {
        repositories,
        session_id,
        clock,
        turns,
        scheduler,
    }
}

/// 仅用 `CronSettings` 覆盖默认 Harness 设置。
pub fn settings_with(cron: CronSettings) -> HarnessSettings {
    HarnessSettings {
        cron,
        ..HarnessSettings::default()
    }
}

/// 在指定会话创建测试任务（UTC 时区，名称固定）。
pub async fn create_schedule(
    scheduler: &Arc<dyn CronScheduler>,
    session_id: &str,
    cron: &str,
    recurring: bool,
    prompt: &str,
) -> CronSchedule {
    scheduler
        .create(CronCreateRequest {
            session_id: session_id.to_owned(),
            cron: cron.to_owned(),
            prompt: prompt.to_owned(),
            recurring,
            timezone: Some("UTC".to_owned()),
            name: Some("测试任务".to_owned()),
        })
        .await
        .expect("创建定时任务")
}

/// 在同一测试库中追加一个会话，用于并发批处理测试。
pub async fn extra_session(repositories: &Repositories) -> String {
    let base = repositories
        .sessions
        .list_sessions()
        .await
        .expect("列出会话")
        .into_iter()
        .next()
        .expect("已存在基础会话");
    repositories
        .sessions
        .create_session(CreateSessionParams {
            project_id: base.project_id,
            title: "extra-session".to_owned(),
            mode: None,
            agent_profile: None,
            cwd: Some(base.cwd),
            additional_dirs: Vec::new(),
            worktree: None,
        })
        .await
        .expect("创建额外会话")
        .id
}

fn build_scheduler(
    repositories: &Repositories,
    provider: Arc<dyn ChatProvider>,
    settings: HarnessSettings,
    clock: Arc<ManualClock>,
) -> (Arc<dyn CronScheduler>, Arc<TurnRegistry>) {
    let clock_dyn: Arc<dyn Clock> = clock;
    let turns = Arc::new(TurnRegistry::with_recovery(
        repositories,
        Arc::clone(&clock_dyn),
    ));
    let settings_provider: Arc<dyn oc_core::harness::SettingsProvider> = Arc::new(settings.clone());
    let loop_runtime = Arc::new(LoopRuntime::for_repositories(&provider, repositories));
    let loop_factory = Arc::new(AgentLoopFactory::new(AgentLoopFactoryDeps {
        runtime: Arc::clone(&loop_runtime),
        repositories: repositories.clone(),
        provider: Arc::clone(&provider),
        policy: Arc::new(RulePolicyEvaluator::new(default_code_rules())),
        approvals: Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
        settings: Arc::clone(&settings_provider),
        hooks: Arc::new(HookRegistry::empty()),
        tools: Arc::new(InMemoryToolRegistry::builtin_code()),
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
    let runtime = CronRuntime {
        repositories: repositories.clone(),
        session_runner,
    };
    let scheduler: Arc<dyn CronScheduler> = Arc::new(DefaultCronScheduler::new(
        runtime,
        Arc::new(settings),
        clock_dyn,
    ));
    (scheduler, turns)
}
