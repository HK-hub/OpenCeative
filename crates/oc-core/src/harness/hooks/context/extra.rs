//! 扩展 Hook 事件上下文构造器：指令、配置、模型切换、权限拒绝、文件、任务、worktree 与通知。

use crate::harness::hooks::{
    ConfigChangePayload, FileChangedPayload, HookScope, InstructionsPayload, ModelSwitchPayload,
    NotificationPayload, PermissionPayload, TaskPayload, WorktreePayload,
};

use super::super::event::HookEvent;
use super::super::payload::HookPayload;
use super::HookContext;

impl HookContext {
    /// 指令文件进入模型上下文上下文。
    pub fn instructions_loaded(scope: HookScope, payload: InstructionsPayload) -> Self {
        Self::new(
            HookEvent::InstructionsLoaded,
            scope,
            HookPayload::Instructions(payload),
        )
    }

    /// 配置热重载上下文。
    pub fn config_change(scope: HookScope, payload: ConfigChangePayload) -> Self {
        Self::new(
            HookEvent::ConfigChange,
            scope,
            HookPayload::ConfigChange(payload),
        )
    }

    /// 模型切换前上下文。
    pub fn pre_model_switch(scope: HookScope, payload: ModelSwitchPayload) -> Self {
        Self::new(
            HookEvent::PreModelSwitch,
            scope,
            HookPayload::ModelSwitch(payload),
        )
    }

    /// 模型切换完成上下文。
    pub fn post_model_switch(scope: HookScope, payload: ModelSwitchPayload) -> Self {
        Self::new(
            HookEvent::PostModelSwitch,
            scope,
            HookPayload::ModelSwitch(payload),
        )
    }

    /// 权限被拒绝上下文。
    pub fn permission_denied(scope: HookScope, payload: PermissionPayload) -> Self {
        Self::new(
            HookEvent::PermissionDenied,
            scope,
            HookPayload::Permission(payload),
        )
    }

    /// 文件变更上下文。
    pub fn file_changed(scope: HookScope, payload: FileChangedPayload) -> Self {
        Self::new(
            HookEvent::FileChanged,
            scope,
            HookPayload::FileChanged(payload),
        )
    }

    /// 任务创建前上下文。
    pub fn task_created(scope: HookScope, payload: TaskPayload) -> Self {
        Self::new(HookEvent::TaskCreated, scope, HookPayload::Task(payload))
    }

    /// 任务完成前上下文。
    pub fn task_completed(scope: HookScope, payload: TaskPayload) -> Self {
        Self::new(HookEvent::TaskCompleted, scope, HookPayload::Task(payload))
    }

    /// worktree 创建前上下文。
    pub fn worktree_create(scope: HookScope, payload: WorktreePayload) -> Self {
        Self::new(
            HookEvent::WorktreeCreate,
            scope,
            HookPayload::Worktree(payload),
        )
    }

    /// worktree 删除前上下文。
    pub fn worktree_remove(scope: HookScope, payload: WorktreePayload) -> Self {
        Self::new(
            HookEvent::WorktreeRemove,
            scope,
            HookPayload::Worktree(payload),
        )
    }

    /// 业务通知上下文。
    pub fn notification(scope: HookScope, payload: NotificationPayload) -> Self {
        Self::new(
            HookEvent::Notification,
            scope,
            HookPayload::Notification(payload),
        )
    }
}
