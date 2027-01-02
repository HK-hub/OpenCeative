//! 状态栏条目目录：稳定 id、别名映射与默认顺序。
//!
//! 与 MiniMax Code 的 `status-line-items` 同构：条目 id 是用户可见配置值
//! （`settings.json` 的 `status_line`），别名仅用于解析旧配置；
//! 条件条目在缺少数据时静默不渲染。

use crate::i18n::Text;

/// 状态栏条目总数（由 [`StatusItem::ALL`] 唯一决定）。
pub const STATUS_ITEM_COUNT: usize = 23;

/// 状态栏条目。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum StatusItem {
    /// 连接状态。
    Connection,
    /// 会话标题。
    SessionTitle,
    /// 工作模式。
    Mode,
    /// Agent Profile。
    Agent,
    /// 模型。
    Model,
    /// 权限模式。
    Permission,
    /// 上下文 token 占用。
    Context,
    /// 控制权。
    Controller,
    /// 工作目录。
    Cwd,
    /// token 用量。
    Tokens,
    /// 成本。
    Cost,
    /// Inbox 队列数。
    Inbox,
    /// 未完成待办数。
    Todos,
    /// 目标状态。
    Goal,
    /// 运行中后台任务数。
    Background,
    /// 子代理数。
    Subagents,
    /// 活跃定时任务数。
    Cron,
    /// 事件触发规则数。
    Triggers,
    /// 记忆条目数。
    Memory,
    /// 技能数。
    Skills,
    /// 通知开关。
    Notifications,
    /// vim 模式。
    Vim,
    /// 团队成员数（Agent Teams 花名册）。
    Team,
}

impl StatusItem {
    /// 全部条目（默认展示顺序）。
    pub const ALL: [StatusItem; STATUS_ITEM_COUNT] = [
        Self::Connection,
        Self::SessionTitle,
        Self::Mode,
        Self::Agent,
        Self::Model,
        Self::Permission,
        Self::Context,
        Self::Controller,
        Self::Cwd,
        Self::Tokens,
        Self::Cost,
        Self::Inbox,
        Self::Todos,
        Self::Goal,
        Self::Background,
        Self::Subagents,
        Self::Cron,
        Self::Triggers,
        Self::Memory,
        Self::Skills,
        Self::Notifications,
        Self::Vim,
        Self::Team,
    ];

    /// 默认启用的条目顺序。
    pub const DEFAULT_ORDER: [StatusItem; 13] = [
        Self::Connection,
        Self::Model,
        Self::Mode,
        Self::Agent,
        Self::Permission,
        Self::Context,
        Self::Controller,
        Self::Tokens,
        Self::Cost,
        Self::Inbox,
        Self::Todos,
        Self::Background,
        Self::Subagents,
    ];

    /// 稳定配置 id（kebab-case）。
    pub const fn id(self) -> &'static str {
        match self {
            Self::Connection => "connection",
            Self::SessionTitle => "session-title",
            Self::Mode => "mode",
            Self::Agent => "agent",
            Self::Model => "model",
            Self::Permission => "permission",
            Self::Context => "context",
            Self::Controller => "controller",
            Self::Cwd => "cwd",
            Self::Tokens => "tokens",
            Self::Cost => "cost",
            Self::Inbox => "inbox",
            Self::Todos => "todos",
            Self::Goal => "goal",
            Self::Background => "background",
            Self::Subagents => "subagents",
            Self::Cron => "cron",
            Self::Triggers => "triggers",
            Self::Memory => "memory",
            Self::Skills => "skills",
            Self::Notifications => "notifications",
            Self::Vim => "vim",
            Self::Team => "team",
        }
    }

    /// 条目标题文案键。
    pub const fn label(self) -> Text {
        match self {
            Self::Connection => Text::StatusItemConnection,
            Self::SessionTitle => Text::StatusItemSessionTitle,
            Self::Mode => Text::StatusItemMode,
            Self::Agent => Text::StatusItemAgent,
            Self::Model => Text::StatusItemModel,
            Self::Permission => Text::StatusItemPermission,
            Self::Context => Text::StatusItemContext,
            Self::Controller => Text::StatusItemController,
            Self::Cwd => Text::StatusItemCwd,
            Self::Tokens => Text::StatusItemTokens,
            Self::Cost => Text::StatusItemCost,
            Self::Inbox => Text::StatusItemInbox,
            Self::Todos => Text::StatusItemTodos,
            Self::Goal => Text::StatusItemGoal,
            Self::Background => Text::StatusItemBackground,
            Self::Subagents => Text::StatusItemSubagents,
            Self::Cron => Text::StatusItemCron,
            Self::Triggers => Text::StatusItemTriggers,
            Self::Memory => Text::StatusItemMemory,
            Self::Skills => Text::StatusItemSkills,
            Self::Notifications => Text::StatusItemNotifications,
            Self::Vim => Text::StatusItemVim,
            Self::Team => Text::StatusItemTeam,
        }
    }

    /// 解析配置 id 或别名；未知值返回 `None`。
    pub fn parse(raw: &str) -> Option<Self> {
        let normalized = raw.trim().to_ascii_lowercase();
        if let Some(item) = Self::ALL.into_iter().find(|item| item.id() == normalized) {
            return Some(item);
        }
        Self::ALIASES
            .iter()
            .find(|(alias, _)| *alias == normalized)
            .map(|(_, item)| *item)
    }

    /// 别名表（旧配置兼容解析；本项目不保留旧实现，仅解析用户手写值）。
    const ALIASES: [(&'static str, StatusItem); 11] = [
        ("status", Self::Connection),
        ("title", Self::SessionTitle),
        ("permissions", Self::Permission),
        ("permission-mode", Self::Permission),
        ("approval-mode", Self::Permission),
        ("workspace", Self::Cwd),
        ("current-dir", Self::Cwd),
        ("usage", Self::Tokens),
        ("sub-agent", Self::Subagents),
        ("schedule", Self::Cron),
        ("teammates", Self::Team),
    ];
}

/// 解析配置值列表：忽略未知 id、去重并保持顺序。
pub fn parse_items(raw: &[String]) -> Vec<StatusItem> {
    let mut items: Vec<StatusItem> = Vec::new();
    for value in raw {
        if let Some(item) = StatusItem::parse(value)
            && !items.contains(&item)
        {
            items.push(item);
        }
    }
    items
}

/// 默认条目顺序。
pub fn default_items() -> Vec<StatusItem> {
    StatusItem::DEFAULT_ORDER.to_vec()
}

/// 解析生效条目顺序；设置为空或全部为未知 id 时回落默认顺序。
pub fn resolve_items(raw: &[String]) -> Vec<StatusItem> {
    let parsed = parse_items(raw);
    if parsed.is_empty() {
        default_items()
    } else {
        parsed
    }
}
