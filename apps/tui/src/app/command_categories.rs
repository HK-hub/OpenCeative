//! 命令分类与命令面板排序：分类分组、最近使用优先与模糊过滤。

use super::commands::{COMMANDS, CommandSpec};
use super::fuzzy::fuzzy_match;
use crate::i18n::Text;

/// 命令面板分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CommandCategory {
    /// 会话与全局界面。
    Session,
    /// 对话与转录操作。
    Conversation,
    /// 工作区、终端与任务控制。
    Workspace,
    /// Agent、模型与自动化。
    Agent,
    /// 目录浏览与诊断。
    Catalog,
    /// 未分类兜底。
    Other,
}

impl CommandCategory {
    /// 稳定的展示顺序。
    pub const fn rank(self) -> u8 {
        match self {
            Self::Session => 0,
            Self::Conversation => 1,
            Self::Workspace => 2,
            Self::Agent => 3,
            Self::Catalog => 4,
            Self::Other => 5,
        }
    }

    /// 分类展示文案键。
    pub const fn label(self) -> Text {
        match self {
            Self::Session => Text::CommandCategorySession,
            Self::Conversation => Text::CommandCategoryConversation,
            Self::Workspace => Text::CommandCategoryWorkspace,
            Self::Agent => Text::CommandCategoryAgent,
            Self::Catalog => Text::CommandCategoryCatalog,
            Self::Other => Text::CommandCategoryOther,
        }
    }
}

impl CommandSpec {
    /// 返回命令所属分类；新增命令必须显式归类。
    pub fn category(&self) -> CommandCategory {
        match self.name {
            "help" | "new" | "sessions" | "resume" | "rename" | "delete" | "archive" | "quit"
            | "theme" | "lang" | "clear" | "settings" | "vim" | "editor" | "statusline" => {
                CommandCategory::Session
            }
            "inbox" | "rewind" | "checkpoint" | "fork" | "search" | "copy" | "backtrack"
            | "export" | "timeline" | "stash" | "raw" | "tab" | "btw" => {
                CommandCategory::Conversation
            }
            "diff" | "worktrees" | "cd" | "pwd" | "add-dir" | "dirs" | "terminal" | "attach"
            | "preview" | "rules" | "ps" | "stop" => CommandCategory::Workspace,
            "model" | "mode" | "agent" | "permissions" | "compact" | "goal" | "plan" | "team"
            | "subagents" | "effort" | "todo" | "tasks" | "bg" | "cron" | "init" | "review" => {
                CommandCategory::Agent
            }
            "prompts" | "skills" | "memory" | "triggers" | "mcp" | "tools" | "status"
            | "doctor" | "usage" | "cost" | "context" | "hooks" | "keymap" => {
                CommandCategory::Catalog
            }
            _ => CommandCategory::Other,
        }
    }
}

/// 命令面板匹配结果：空查询按分类与 MRU 排序，有查询时按相关度与 MRU 排序。
pub fn palette_matches(query: &str, recent: &[String]) -> Vec<&'static CommandSpec> {
    let query = query.trim();
    let mut scored: Vec<(usize, i32, usize, &CommandSpec)> = COMMANDS
        .iter()
        .enumerate()
        .filter_map(|(index, command)| {
            let matched = fuzzy_match(query, command.name);
            matched.matches.then_some((
                index,
                matched.score,
                recent_rank(recent, command.name),
                command,
            ))
        })
        .collect();
    if query.is_empty() {
        scored.sort_by(|left, right| {
            left.3
                .category()
                .rank()
                .cmp(&right.3.category().rank())
                .then_with(|| left.2.cmp(&right.2))
                .then_with(|| left.0.cmp(&right.0))
        });
    } else {
        scored.sort_by(|left, right| {
            left.1
                .cmp(&right.1)
                .then_with(|| left.2.cmp(&right.2))
                .then_with(|| left.0.cmp(&right.0))
        });
    }
    scored
        .into_iter()
        .map(|(_, _, _, command)| command)
        .collect()
}

fn recent_rank(recent: &[String], name: &str) -> usize {
    recent
        .iter()
        .position(|candidate| candidate == name)
        .unwrap_or(usize::MAX)
}
