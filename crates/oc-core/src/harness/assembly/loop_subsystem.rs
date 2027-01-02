//! Loop 子系统装配：技能目录、模式/Agent 注册表、指令加载器、Turn 注册表与检查点管理器。

use std::sync::Arc;

use crate::domain::repositories::Repositories;
use crate::harness::agent::AgentRegistry;
use crate::harness::checkpoint::{
    CheckpointManager, CheckpointManagerDeps, DefaultCheckpointManager,
    GitShadowWorkspaceSnapshotBackend, default_app_data_dir,
};
use crate::harness::context::FileProjectInstructionsLoader;
use crate::harness::driver::{LoopRuntime, LoopRuntimeDeps, TurnRegistry};
use crate::harness::mode::ModeRegistry;
use crate::harness::provider::ChatProvider;
use crate::harness::settings::SettingsProvider;
use crate::harness::skills::{FileSkillCatalog, SkillCatalog};
use crate::harness::telemetry::TelemetrySink;

use super::builders::build_turns;

pub(super) struct LoopSubsystemInput<'a> {
    pub(super) repositories: &'a Repositories,
    pub(super) provider: &'a Arc<dyn ChatProvider>,
    pub(super) telemetry: Arc<dyn TelemetrySink>,
    pub(super) settings: Arc<dyn SettingsProvider>,
}

pub(super) struct LoopSubsystem {
    pub(super) runtime: LoopRuntime,
    pub(super) turns: Arc<TurnRegistry>,
    pub(super) checkpoints: Arc<dyn CheckpointManager>,
}

pub(super) fn build_loop_subsystem(input: LoopSubsystemInput<'_>) -> LoopSubsystem {
    let skills: Arc<dyn SkillCatalog> = Arc::new(FileSkillCatalog::user_default());
    let modes = Arc::new(ModeRegistry::builtin());
    let agents = Arc::new(AgentRegistry::builtin());
    let instruction_settings = Arc::clone(&input.settings);
    let mut runtime = LoopRuntime::assemble(LoopRuntimeDeps {
        provider: input.provider,
        repositories: input.repositories,
        telemetry: input.telemetry,
        skills,
        modes,
        agents,
    });
    runtime.instructions_loader =
        Arc::new(FileProjectInstructionsLoader::new().with_settings(instruction_settings));
    let turns = build_turns(input.repositories, &runtime.clock);
    let checkpoints: Arc<dyn CheckpointManager> =
        Arc::new(DefaultCheckpointManager::new(CheckpointManagerDeps {
            repositories: input.repositories.clone(),
            clock: Arc::clone(&runtime.clock),
            ids: Arc::clone(&runtime.ids),
            backend: Arc::new(GitShadowWorkspaceSnapshotBackend::new(
                default_app_data_dir(),
            )),
            settings: input.settings,
            scope_resolver: Arc::clone(&runtime.scope_resolver),
            turns: Arc::clone(&turns),
        }));
    runtime.checkpoints = Arc::clone(&checkpoints);
    LoopSubsystem {
        runtime,
        turns,
        checkpoints,
    }
}
