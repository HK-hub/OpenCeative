//! 内置 slash 命令规格（名称与双语说明集中定义）。

use crate::i18n::Locale;

/// 命令规格。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandSpec {
    /// 命令名（不含 `/`）。
    pub name: &'static str,
    /// 中文说明。
    pub zh: &'static str,
    /// 英文说明。
    pub en: &'static str,
}

impl CommandSpec {
    /// 按语言返回说明。
    pub fn description(&self, locale: Locale) -> &'static str {
        match locale {
            Locale::ZhCn => self.zh,
            Locale::EnUs => self.en,
        }
    }
}

/// 内置命令清单（T1 范围）。
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        name: "help",
        zh: "显示帮助与快捷键",
        en: "Show help and shortcuts",
    },
    CommandSpec {
        name: "new",
        zh: "新建会话",
        en: "Create a new session",
    },
    CommandSpec {
        name: "sessions",
        zh: "切换会话",
        en: "Switch session",
    },
    CommandSpec {
        name: "tab",
        zh: "会话标签（next/prev/close/list）",
        en: "Session tabs (next/prev/close/list)",
    },
    CommandSpec {
        name: "model",
        zh: "选择模型",
        en: "Select model",
    },
    CommandSpec {
        name: "mode",
        zh: "切换工作模式",
        en: "Switch work mode",
    },
    CommandSpec {
        name: "agent",
        zh: "选择 Agent Profile",
        en: "Select agent profile",
    },
    CommandSpec {
        name: "permissions",
        zh: "切换权限模式",
        en: "Cycle permission mode",
    },
    CommandSpec {
        name: "compact",
        zh: "压缩当前会话上下文",
        en: "Compact session context",
    },
    CommandSpec {
        name: "status",
        zh: "显示会话与连接状态",
        en: "Show session and connection status",
    },
    CommandSpec {
        name: "theme",
        zh: "切换 dark/light 主题",
        en: "Toggle dark/light theme",
    },
    CommandSpec {
        name: "lang",
        zh: "切换中英文",
        en: "Toggle Chinese/English",
    },
    CommandSpec {
        name: "clear",
        zh: "清空当前转录视图",
        en: "Clear transcript view",
    },
    CommandSpec {
        name: "quit",
        zh: "退出客户端",
        en: "Quit",
    },
    CommandSpec {
        name: "inbox",
        zh: "Inbox 队列面板",
        en: "Inbox queue panel",
    },
    CommandSpec {
        name: "rewind",
        zh: "检查点与回退",
        en: "Checkpoints and rewind",
    },
    CommandSpec {
        name: "checkpoint",
        zh: "创建检查点（可选标签）",
        en: "Create checkpoint (optional label)",
    },
    CommandSpec {
        name: "fork",
        zh: "分叉当前会话（可选标题）",
        en: "Fork current session (optional title)",
    },
    CommandSpec {
        name: "resume",
        zh: "恢复/切换历史会话",
        en: "Resume/switch session",
    },
    CommandSpec {
        name: "search",
        zh: "搜索转录内容",
        en: "Search transcript",
    },
    CommandSpec {
        name: "copy",
        zh: "复制最后一条助手消息（copy code 仅代码块）",
        en: "Copy last assistant message (or: copy code)",
    },
    CommandSpec {
        name: "todo",
        zh: "待办清单面板",
        en: "Todo list panel",
    },
    CommandSpec {
        name: "tasks",
        zh: "任务板面板",
        en: "Task board panel",
    },
    CommandSpec {
        name: "goal",
        zh: "会话目标（文本/pause/resume/clear）",
        en: "Session goal (text/pause/resume/clear)",
    },
    CommandSpec {
        name: "bg",
        zh: "后台任务面板",
        en: "Background tasks panel",
    },
    CommandSpec {
        name: "ps",
        zh: "查看后台任务面板",
        en: "Show background tasks panel",
    },
    CommandSpec {
        name: "stop",
        zh: "终止本会话后台任务与终端（需确认）",
        en: "Stop this session's background tasks and terminals (confirm)",
    },
    CommandSpec {
        name: "cron",
        zh: "定时任务面板",
        en: "Cron schedules panel",
    },
    CommandSpec {
        name: "subagents",
        zh: "子代理面板",
        en: "Subagents panel",
    },
    CommandSpec {
        name: "rules",
        zh: "权限规则页",
        en: "Permission rules page",
    },
    CommandSpec {
        name: "settings",
        zh: "设置页",
        en: "Settings page",
    },
    CommandSpec {
        name: "keymap",
        zh: "打开键位设置页",
        en: "Open keymap settings",
    },
    CommandSpec {
        name: "terminal",
        zh: "终端面板（可选启动命令）",
        en: "Terminal panel (optional command)",
    },
    CommandSpec {
        name: "attach",
        zh: "附加本地文件到消息",
        en: "Attach a local file to next message",
    },
    CommandSpec {
        name: "preview",
        zh: "预览图片附件（可选序号）",
        en: "Preview image attachment (optional index)",
    },
    CommandSpec {
        name: "vim",
        zh: "切换 vim 输入模式",
        en: "Toggle vim input mode",
    },
    CommandSpec {
        name: "statusline",
        zh: "配置状态栏条目",
        en: "Configure status line items",
    },
    CommandSpec {
        name: "backtrack",
        zh: "回溯历史消息并分叉",
        en: "Backtrack messages and fork",
    },
    CommandSpec {
        name: "rename",
        zh: "重命名当前会话",
        en: "Rename current session",
    },
    CommandSpec {
        name: "export",
        zh: "导出转录为 Markdown（可选路径）",
        en: "Export transcript as Markdown (optional path)",
    },
    CommandSpec {
        name: "raw",
        zh: "纯文本转录 pager（便于复制）",
        en: "Raw text transcript pager (copy-friendly)",
    },
    CommandSpec {
        name: "btw",
        zh: "基于当前会话上下文侧问（不写入历史）",
        en: "Ask a side question from session context (not saved)",
    },
    CommandSpec {
        name: "diff",
        zh: "查看工作区 Git 差异（可选路径）",
        en: "Show workspace Git diff (optional path)",
    },
    CommandSpec {
        name: "prompts",
        zh: "浏览内置提示词模板",
        en: "Browse prompt templates",
    },
    CommandSpec {
        name: "skills",
        zh: "浏览技能与正文",
        en: "Browse skills and bodies",
    },
    CommandSpec {
        name: "memory",
        zh: "浏览长期记忆",
        en: "Browse long-term memory",
    },
    CommandSpec {
        name: "triggers",
        zh: "浏览事件触发规则",
        en: "Browse event triggers",
    },
    CommandSpec {
        name: "mcp",
        zh: "处理 MCP 交互请求",
        en: "Handle MCP elicitations",
    },
    CommandSpec {
        name: "tools",
        zh: "浏览当前模式工具与权限",
        en: "Browse mode tools and permissions",
    },
    CommandSpec {
        name: "doctor",
        zh: "运行诊断（连接与 Core 健康）",
        en: "Runtime diagnostics (connection and Core health)",
    },
    CommandSpec {
        name: "usage",
        zh: "查看 token 用量与成本",
        en: "Show token usage and cost",
    },
    CommandSpec {
        name: "cost",
        zh: "查看持久化账单明细",
        en: "Show persisted billing details",
    },
    CommandSpec {
        name: "context",
        zh: "查看上下文窗口与统计",
        en: "Show context window and session stats",
    },
    CommandSpec {
        name: "plan",
        zh: "切换到计划模式（/plan off 退出）",
        en: "Switch to plan mode (/plan off to exit)",
    },
    CommandSpec {
        name: "init",
        zh: "让 Agent 生成/更新 AGENTS.md",
        en: "Ask the agent to create or update AGENTS.md",
    },
    CommandSpec {
        name: "review",
        zh: "让 Agent 审查当前改动（可附指令）",
        en: "Ask the agent to review changes (optional instructions)",
    },
    CommandSpec {
        name: "hooks",
        zh: "查看 Hook 配置与生效值",
        en: "Show hook configuration and effective values",
    },
    CommandSpec {
        name: "timeline",
        zh: "时间线：按消息跳转转录",
        en: "Timeline: jump through transcript",
    },
    CommandSpec {
        name: "team",
        zh: "查看 Agent Team 花名册",
        en: "Show agent team roster",
    },
    CommandSpec {
        name: "worktrees",
        zh: "浏览仓库 Worktree 并切换工作目录",
        en: "Browse repository worktrees and switch cwd",
    },
    CommandSpec {
        name: "cd",
        zh: "切换会话工作目录",
        en: "Change session working directory",
    },
    CommandSpec {
        name: "pwd",
        zh: "显示当前会话工作目录",
        en: "Show current session working directory",
    },
    CommandSpec {
        name: "add-dir",
        zh: "添加附加授权工作目录",
        en: "Add an additional authorized working directory",
    },
    CommandSpec {
        name: "dirs",
        zh: "查看主工作目录与附加授权目录",
        en: "Show main and additional authorized directories",
    },
    CommandSpec {
        name: "stash",
        zh: "暂存当前输入草稿（/stash pop 恢复）",
        en: "Stash composer draft (/stash pop to restore)",
    },
    CommandSpec {
        name: "effort",
        zh: "选择推理强度（Codex/OpenAI 兼容模型）",
        en: "Select reasoning effort (Codex/OpenAI compatible models)",
    },
    CommandSpec {
        name: "delete",
        zh: "删除当前会话（需确认）",
        en: "Delete current session (requires confirmation)",
    },
    CommandSpec {
        name: "archive",
        zh: "归档或取消归档会话",
        en: "Archive or unarchive session",
    },
    CommandSpec {
        name: "editor",
        zh: "在外部编辑器中编辑当前输入",
        en: "Edit current input in external editor",
    },
];

/// 命令别名表（对齐 OpenCode/Codex 常见别名）。
pub const COMMAND_ALIASES: &[(&str, &str)] = &[
    ("continue", "resume"),
    ("checkpoints", "rewind"),
    ("exit", "quit"),
    ("themes", "theme"),
    ("models", "model"),
    ("mcps", "mcp"),
    ("stats", "usage"),
    ("agents", "subagents"),
    ("teammates", "team"),
    ("worktree", "worktrees"),
    ("add-dirs", "add-dir"),
];

/// 把别名解析为规范命令名；未命中时原样返回。
pub fn canonical(name: &str) -> &str {
    COMMAND_ALIASES
        .iter()
        .find(|(alias, _)| *alias == name)
        .map(|(_, target)| *target)
        .unwrap_or(name)
}

/// 按名称查找命令规格。
pub fn find(name: &str) -> Option<&'static CommandSpec> {
    let name = canonical(name);
    COMMANDS.iter().find(|spec| spec.name == name)
}
