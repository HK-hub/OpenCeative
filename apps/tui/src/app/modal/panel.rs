//! 面板类别与设置页标签枚举。

/// 列表面板类别（Todo / Task / Goal / Cron / Background / Subagents / Worktrees）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelKind {
    /// 会话待办。
    Todo,
    /// 任务板。
    Tasks,
    /// 会话目标。
    Goal,
    /// Cron 定时任务。
    Cron,
    /// 后台任务。
    Background,
    /// 子代理会话。
    Subagents,
    /// 团队成员（Agent Teams 花名册）。
    Team,
    /// 仓库 worktree 记录（只读浏览与切换 cwd）。
    Worktrees,
}

/// 设置页标签。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    /// 本地 TUI 偏好。
    Local,
    /// Core 配置中心。
    Core,
    /// 键位覆盖。
    Keymap,
}

/// 目录面板类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogKind {
    /// 内置系统提示词模板。
    Prompts,
    /// 项目可见技能。
    Skills,
    /// 长期记忆。
    Memory,
    /// 会话事件触发规则。
    Triggers,
    /// 挂起中的 MCP elicitation。
    Mcp,
    /// 当前模式暴露的工具。
    Tools,
}
