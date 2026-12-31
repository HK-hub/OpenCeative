//! 命令定义数据类型。

/// 命令来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandSource {
    /// 内置命令（`/help`、`/skill`）。
    Builtin,
    /// 用户目录 `~/.opencreative/commands`。
    User,
    /// 项目目录 `<workspace>/.opencreative/commands`。
    Project,
}

/// 一条可展开的命令定义。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandDefinition {
    /// 规范命令名；嵌套目录使用 `:` 分隔。
    pub name: String,
    /// frontmatter 中的可选描述。
    pub description: Option<String>,
    /// Prompt 模板正文。
    pub template: String,
    /// 命令来源。
    pub source: CommandSource,
}
