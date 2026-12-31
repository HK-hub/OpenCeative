//! 扩展 Hook 负载：指令、文件变更、通知、模型切换、配置变更、任务与 worktree。

/// 项目/用户指令文件加载负载（`InstructionsLoaded`）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InstructionsPayload {
    /// 指令文件规范路径。
    pub file_path: String,
    /// 指令来源类型（`User`/`Project`/`Local`）。
    pub memory_type: String,
    /// 加载原因（`session_start`/`nested_traversal`/`compact`）。
    pub load_reason: String,
}

/// 工具驱动的文件变更负载（`FileChanged`）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FileChangedPayload {
    /// 变更后的目标路径（工作区相对或工具参数原值）。
    pub path: String,
    /// 移动/重命名前的原路径。
    pub previous_path: Option<String>,
    /// 操作类型：`write`/`edit`/`delete`/`move`。
    pub operation: String,
    /// 触发变更的工具名。
    pub tool: String,
    /// 工具调用标识。
    pub tool_use_id: Option<String>,
}

/// 业务通知负载（`Notification`）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NotificationPayload {
    /// 通知类型：`background_task`/`subagent`/`team_message`/`cron`。
    pub kind: String,
    /// 通知文本摘要（已由业务脱敏/限长）。
    pub message: String,
    /// 所属会话标识。
    pub session_id: Option<String>,
}

/// 通知 Hook payload 中 message 字段的最大字符数。
pub const MAX_NOTIFICATION_MESSAGE_CHARS: usize = 2_000;

impl NotificationPayload {
    /// 创建通知负载并对消息做字符上限截断。
    pub fn new(
        kind: impl Into<String>,
        message: impl Into<String>,
        session_id: Option<String>,
    ) -> Self {
        let message: String = message.into();
        let message = if message.chars().count() <= MAX_NOTIFICATION_MESSAGE_CHARS {
            message
        } else {
            let mut truncated: String = message
                .chars()
                .take(MAX_NOTIFICATION_MESSAGE_CHARS)
                .collect();
            truncated.push_str("...[通知已截断]");
            truncated
        };
        Self {
            kind: kind.into(),
            message,
            session_id,
        }
    }
}

/// 自动模型切换负载（`PreModelSwitch`/`PostModelSwitch`）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModelSwitchPayload {
    /// 切换前模型。
    pub from_model: String,
    /// 切换后模型。
    pub to_model: String,
    /// 切换原因（恢复决策原因）。
    pub reason: String,
    /// 触发来源（当前为 `auto`）。
    pub source: String,
}

/// 配置热重载负载（`ConfigChange`）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConfigChangePayload {
    /// 配置变更来源（当前为 `reload`）。
    pub source: String,
    /// 新发布配置代际。
    pub generation: u64,
    /// 是否存在需重启才能生效的配置项。
    pub restart_required: bool,
}

/// 任务生命周期负载（`TaskCreated`/`TaskCompleted`）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TaskPayload {
    /// 任务标识；`TaskCreated` 在创建前为 `None`。
    pub task_id: Option<String>,
    /// 任务标题。
    pub subject: String,
    /// 任务说明。
    pub description: Option<String>,
    /// 依赖任务标识。
    pub blocked_by: Vec<String>,
    /// 任务状态（`TaskCompleted` 使用）。
    pub status: Option<String>,
    /// 任务 revision（`TaskCompleted` 使用）。
    pub revision: Option<u64>,
}

/// worktree 生命周期负载（`WorktreeCreate`/`WorktreeRemove`）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorktreePayload {
    /// worktree 名称。
    pub name: String,
    /// worktree 路径（创建/删除完成前可能为空）。
    pub path: Option<String>,
    /// worktree 分支。
    pub branch: Option<String>,
    /// 绑定任务标识。
    pub task_id: Option<String>,
    /// 删除时是否显式丢弃未提交变更。
    pub discard_changes: Option<bool>,
}
