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
];

/// 按名称查找命令规格。
pub fn find(name: &str) -> Option<&'static CommandSpec> {
    COMMANDS.iter().find(|spec| spec.name == name)
}
