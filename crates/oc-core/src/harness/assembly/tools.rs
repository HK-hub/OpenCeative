//! 工具注册装配：内置工具、后台任务、子代理、Cron、Agent Teams 与 Worktree 工具按设置开关注册。

use std::sync::Arc;

use crate::harness::background::{
    BackgroundCompletionSink, BackgroundRuntime, BackgroundTaskManager,
    DefaultBackgroundCompletionSink, DefaultBackgroundTaskManager,
};
use crate::harness::cron::{CronRuntime, CronScheduler, DefaultCronScheduler};
use crate::harness::discovery::Bm25TextRanker;
use crate::harness::question::QuestionGateway;
use crate::harness::skills::SkillCatalog;
use crate::harness::subagent::{
    DefaultSubagentManager, ParentAwareSubagentModelResolver, SubagentManager, SubagentRegistry,
    SubagentRuntime,
};
use crate::harness::team::{DefaultTeamManager, TeamManager, TeamRuntime};
use crate::harness::tools::{
    BuiltinToolDeps, CheckInboxTool, CleanupWorktreesTool, CreateWorktreePrTool,
    CreateWorktreeTool, CronCreateTool, CronDeleteTool, CronListTool, CronPauseTool,
    CronResumeTool, InMemoryToolRegistry, KeepWorktreeTool, MergeWorktreeTool,
    PlanApprovalResponseTool, RemoveWorktreeTool, SendMessageTool, ShutdownResponseTool,
    ShutdownTeammateTool, SkillSearchTool, SpawnTeammateTool, SubagentKillTool, SubagentListTool,
    SubagentTool, SubagentWaitTool, SubmitPlanTool, TeamListTool, ToolRegistry, ToolSearchTool,
};
use crate::harness::worktree::WorktreeManager;

use super::parts::ToolAssembly;

/// 装配结果：工具注册表、后台任务、定时任务与团队管理端口。
pub(super) struct AssembledTools {
    pub(super) tools: Arc<dyn ToolRegistry>,
    pub(super) cron: Arc<dyn CronScheduler>,
    pub(super) team: Arc<dyn TeamManager>,
    pub(super) background: Arc<dyn BackgroundTaskManager>,
}

/// 依次构造基础工具注册表、后台任务管理器、子代理、Cron/Teams/Worktree 运行时并注册对应工具。
pub(super) fn assemble_tools(parts: ToolAssembly<'_>) -> AssembledTools {
    let registry = InMemoryToolRegistry::new();
    let base_tools: Arc<dyn ToolRegistry> = Arc::new(registry.clone());
    let background = build_background_manager(&parts, Arc::clone(&base_tools));
    register_builtin_tools(&registry, &parts, &background);
    let initial = parts.settings.snapshot();
    if initial.subagent.enabled {
        register_subagent_tools(&registry, &parts);
    }
    let cron = build_cron_scheduler(&parts, Arc::clone(&base_tools));
    let team = build_team_manager(&parts, base_tools);
    register_optional_tools(&registry, &parts, &cron, &team);
    AssembledTools {
        tools: Arc::new(registry),
        cron,
        team,
        background,
    }
}

fn build_background_manager(
    parts: &ToolAssembly<'_>,
    tools: Arc<dyn ToolRegistry>,
) -> Arc<dyn BackgroundTaskManager> {
    let runtime = BackgroundRuntime {
        repositories: parts.repositories.clone(),
        provider: Arc::clone(parts.provider),
        tools,
        policy: Arc::clone(parts.policy),
        approvals: Arc::clone(parts.approvals),
        turns: Arc::clone(parts.turns),
        settings: Arc::clone(parts.settings),
        hooks: Arc::clone(parts.hooks),
        loop_runtime: Arc::clone(parts.loop_runtime),
    };
    let completion: Arc<dyn BackgroundCompletionSink> =
        Arc::new(DefaultBackgroundCompletionSink::new(runtime));
    Arc::new(DefaultBackgroundTaskManager::new(
        Arc::clone(&parts.repositories.background_tasks),
        Arc::clone(parts.settings),
        Arc::clone(parts.clock),
        Some(completion),
    ))
}

fn register_builtin_tools(
    registry: &InMemoryToolRegistry,
    parts: &ToolAssembly<'_>,
    background: &Arc<dyn BackgroundTaskManager>,
) {
    // 技能开关关闭时不注册 load_skill，模型也就无法按需加载正文。
    let skills: Option<Arc<dyn SkillCatalog>> = if parts.settings.snapshot().skills.enabled {
        Some(Arc::clone(parts.skills))
    } else {
        None
    };
    let goals = parts
        .settings
        .snapshot()
        .goal
        .enabled
        .then(|| Arc::clone(&parts.loop_runtime.goal_manager));
    let question = parts
        .settings
        .snapshot()
        .question
        .enabled
        .then(|| Arc::clone(parts.questions) as Arc<dyn QuestionGateway>);
    registry.register_builtin_tools(BuiltinToolDeps {
        memory: Some(Arc::clone(&parts.repositories.memories)),
        // 使用组合根装配的混合检索端口，使 memory_search 与模型步召回共享词面+语义检索语义。
        memory_retriever: Some(Arc::clone(&parts.loop_runtime.memory_retriever)),
        skills,
        tasks: Some(Arc::clone(&parts.repositories.tasks)),
        background: Some(Arc::clone(background)),
        question,
        spills: Some(Arc::clone(&parts.repositories.spills)),
        todos: Arc::clone(&parts.repositories.todos),
        goals,
        ..BuiltinToolDeps::default()
    });
    let snapshot = parts.settings.snapshot();
    if snapshot.tool_search.enabled {
        registry.register(Arc::new(ToolSearchTool::new(Arc::new(Bm25TextRanker))));
    }
    if snapshot.skills.enabled && snapshot.skills.search_enabled {
        registry.register(Arc::new(SkillSearchTool::new(
            Arc::clone(parts.skills),
            Arc::new(Bm25TextRanker),
        )));
    }
}

fn build_cron_scheduler(
    parts: &ToolAssembly<'_>,
    tools: Arc<dyn ToolRegistry>,
) -> Arc<dyn CronScheduler> {
    Arc::new(DefaultCronScheduler::new(
        CronRuntime {
            repositories: parts.repositories.clone(),
            provider: Arc::clone(parts.provider),
            tools,
            policy: Arc::clone(parts.policy),
            approvals: Arc::clone(parts.approvals),
            turns: Arc::clone(parts.turns),
            hooks: Arc::clone(parts.hooks),
            loop_runtime: Arc::clone(parts.loop_runtime),
        },
        Arc::clone(parts.settings),
        Arc::clone(parts.clock),
    ))
}

fn build_team_manager(
    parts: &ToolAssembly<'_>,
    tools: Arc<dyn ToolRegistry>,
) -> Arc<dyn TeamManager> {
    Arc::new(DefaultTeamManager::new(TeamRuntime {
        repositories: parts.repositories.clone(),
        provider: Arc::clone(parts.provider),
        tools,
        policy: Arc::clone(parts.policy),
        approvals: Arc::clone(parts.approvals),
        turns: Arc::clone(parts.turns),
        settings: Arc::clone(parts.settings),
        clock: Arc::clone(parts.clock),
        hooks: Arc::clone(parts.hooks),
        loop_runtime: Arc::clone(parts.loop_runtime),
    }))
}

fn register_optional_tools(
    registry: &InMemoryToolRegistry,
    parts: &ToolAssembly<'_>,
    cron: &Arc<dyn CronScheduler>,
    team: &Arc<dyn TeamManager>,
) {
    let initial = parts.settings.snapshot();
    if initial.cron.enabled {
        register_cron_tools(registry, cron);
    }
    if initial.team.enabled {
        register_team_tools(registry, team);
    }
    if initial.worktree.enabled {
        register_worktree_tools(registry, parts.worktree);
    }
}

fn register_cron_tools(registry: &InMemoryToolRegistry, scheduler: &Arc<dyn CronScheduler>) {
    registry.register(Arc::new(CronCreateTool::new(scheduler)));
    registry.register(Arc::new(CronListTool::new(scheduler)));
    registry.register(Arc::new(CronDeleteTool::new(scheduler)));
    registry.register(Arc::new(CronPauseTool::new(scheduler)));
    registry.register(Arc::new(CronResumeTool::new(scheduler)));
}

fn register_team_tools(registry: &InMemoryToolRegistry, manager: &Arc<dyn TeamManager>) {
    registry.register(Arc::new(SpawnTeammateTool::new(manager)));
    registry.register(Arc::new(SendMessageTool::new(manager)));
    registry.register(Arc::new(CheckInboxTool::new(manager)));
    registry.register(Arc::new(TeamListTool::new(manager)));
    registry.register(Arc::new(ShutdownTeammateTool::new(manager)));
    registry.register(Arc::new(ShutdownResponseTool::new(manager)));
    registry.register(Arc::new(SubmitPlanTool::new(manager)));
    registry.register(Arc::new(PlanApprovalResponseTool::new(manager)));
}

fn register_worktree_tools(registry: &InMemoryToolRegistry, manager: &Arc<dyn WorktreeManager>) {
    registry.register(Arc::new(CreateWorktreeTool::new(manager)));
    registry.register(Arc::new(RemoveWorktreeTool::new(manager)));
    registry.register(Arc::new(KeepWorktreeTool::new(manager)));
    registry.register(Arc::new(MergeWorktreeTool::new(manager)));
    registry.register(Arc::new(CreateWorktreePrTool::new(manager)));
    registry.register(Arc::new(CleanupWorktreesTool::new(manager)));
}

fn register_subagent_tools(registry: &InMemoryToolRegistry, parts: &ToolAssembly<'_>) {
    let base_tools: Arc<dyn ToolRegistry> = Arc::new(registry.clone());
    let runtime = SubagentRuntime {
        repositories: parts.repositories.clone(),
        provider: Arc::clone(parts.provider),
        tools: base_tools,
        policy: Arc::clone(parts.policy),
        approvals: Arc::clone(parts.approvals),
        turns: Arc::clone(parts.turns),
        hooks: Arc::clone(parts.hooks),
        loop_runtime: Arc::clone(parts.loop_runtime),
    };
    let manager: Arc<dyn SubagentManager> = Arc::new(DefaultSubagentManager::new(
        runtime,
        Arc::clone(parts.settings),
        Arc::new(SubagentRegistry::builtin()),
        Arc::new(ParentAwareSubagentModelResolver::new(
            Arc::clone(&parts.loop_runtime.scope_resolver),
            Arc::clone(parts.settings),
        )),
    ));
    registry.register(Arc::new(SubagentTool::new(Arc::clone(&manager))));
    registry.register(Arc::new(SubagentListTool::new(Arc::clone(&manager))));
    registry.register(Arc::new(SubagentWaitTool::new(Arc::clone(&manager))));
    registry.register(Arc::new(SubagentKillTool::new(manager)));
}
