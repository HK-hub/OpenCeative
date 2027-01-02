//! 会话面板数据缓存：Todo / Task / Goal / Cron / Background。
//!
//! 这些数据由 Core 的 `*.list` / `goal.get` RPC 拉取并缓存；面板渲染、
//! 侧栏徽标与命令都以本结构为唯一数据源，避免各 UI 组件重复请求。

use oc_protocol::{
    BackgroundTaskDto, CronScheduleDto, SessionGoal, TaskItemDto, TeamMemberDto, TodoItem,
    WorktreeDto,
};

/// 面板数据缓存。
#[derive(Debug, Clone, Default)]
pub struct PanelsData {
    /// 会话待办清单。
    pub todos: Vec<TodoItem>,
    /// 任务板条目。
    pub tasks: Vec<TaskItemDto>,
    /// 会话目标；未设置时为 `None`。
    pub goal: Option<SessionGoal>,
    /// Cron 定时任务。
    pub crons: Vec<CronScheduleDto>,
    /// 后台任务。
    pub background: Vec<BackgroundTaskDto>,
    /// 团队成员（来自 `team.roster`）。
    pub team: Vec<TeamMemberDto>,
    /// 当前仓库 worktree 记录（来自 `worktree.list`）。
    pub worktrees: Vec<WorktreeDto>,
}

impl PanelsData {
    /// 未完成待办数（pending + in_progress）。
    pub fn pending_todos(&self) -> usize {
        self.todos
            .iter()
            .filter(|todo| todo.status != oc_protocol::TodoStatus::Completed)
            .count()
    }

    /// 运行中的后台任务数。
    pub fn running_background(&self) -> usize {
        self.background
            .iter()
            .filter(|task| task.status == BACKGROUND_RUNNING)
            .count()
    }

    /// 活跃的 Cron 任务数。
    pub fn active_crons(&self) -> usize {
        self.crons
            .iter()
            .filter(|cron| cron.status == CRON_ACTIVE)
            .count()
    }

    /// 是否有活跃目标。
    pub fn has_active_goal(&self) -> bool {
        self.goal
            .as_ref()
            .is_some_and(|goal| goal.status == oc_protocol::GoalStatus::Active)
    }
}

/// 后台任务运行中状态值。
pub const BACKGROUND_RUNNING: &str = "running";
/// Cron 调度活跃状态值。
pub const CRON_ACTIVE: &str = "active";
