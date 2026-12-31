//! 组合根辅助构造器：策略管道、Turn 注册表、Worktree 管理器与执行环境解析器。

use std::sync::Arc;

use crate::config_system::{ConfigResolver, ConfigService, DefaultConfigValidator};
use crate::domain::repositories::Repositories;
use crate::harness::clock::Clock;
use crate::harness::driver::TurnRegistry;
use crate::harness::execution::{ExecutionEnvironmentRegistry, ExecutionEnvironmentResolver};
use crate::harness::policy::{PermissionPolicyEvaluator, PolicyEvaluator, PolicyPipeline};
use crate::harness::settings::SettingsProvider;
use crate::harness::worktree::{
    DefaultWorktreeManager, GhCliPullRequestProvider, GitCliWorktree, WorktreeManager,
};

/// 构造默认策略评估管道：规则评估器作为第一层。
pub(super) fn build_policy(settings: Arc<dyn SettingsProvider>) -> Arc<dyn PolicyEvaluator> {
    Arc::new(PolicyPipeline::builtin(Arc::new(
        PermissionPolicyEvaluator::new(settings),
    )))
}

/// 构造带恢复能力的每会话单 turn 协调器。
pub(super) fn build_turns(
    repositories: &Repositories,
    clock: &Arc<dyn Clock>,
) -> Arc<TurnRegistry> {
    Arc::new(TurnRegistry::with_recovery(
        repositories.run_snapshots.clone(),
        repositories.events.clone(),
        Arc::clone(clock),
    ))
}

/// 构造任务级 Git worktree 管理器，Git 操作经 `WorktreeGit` 端口封装。
pub(super) fn build_worktree_manager(
    repositories: &Repositories,
    clock: &Arc<dyn Clock>,
    settings: &Arc<dyn SettingsProvider>,
) -> Arc<dyn WorktreeManager> {
    Arc::new(DefaultWorktreeManager::new(
        Arc::clone(&repositories.worktrees),
        Arc::clone(&repositories.tasks),
        Arc::new(GitCliWorktree::new().with_settings(Arc::clone(settings))),
        Arc::new(GhCliPullRequestProvider::new().with_settings(Arc::clone(settings))),
        Arc::clone(clock),
    ))
}

/// 构造执行环境解析器：从数据库配置读取环境类型并匹配已注册后端。
pub(crate) fn build_environment_resolver(
    repositories: &Repositories,
) -> Arc<ExecutionEnvironmentResolver> {
    let config_resolver: Arc<dyn ConfigResolver> = Arc::new(ConfigService::new(
        repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    ));
    Arc::new(ExecutionEnvironmentResolver::new(
        Arc::new(ExecutionEnvironmentRegistry::builtin()),
        config_resolver,
    ))
}
