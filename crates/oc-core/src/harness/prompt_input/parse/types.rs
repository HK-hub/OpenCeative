//! 提示词输入语法树。

/// 消息起始的斜杠命令调用。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandInvocation {
    /// 命令名（嵌套命令以 `:` 分隔）。
    pub name: String,
    /// 命令后的原始参数文本。
    pub args: String,
}

/// 文件引用的行范围（1-based）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineRange {
    /// 起始行。
    pub start: u64,
    /// 可选结束行（包含）；`None` 表示仅起始行。
    pub end: Option<u64>,
}

/// `@file` 提及。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileMention {
    /// 用户输入的引用路径。
    pub path: String,
    /// 可选行范围。
    pub line_range: Option<LineRange>,
}

/// 解析结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedPrompt {
    /// 用户原始文本。
    pub text: String,
    /// 消息起始的斜杠命令。
    pub command: Option<CommandInvocation>,
    /// `$skill` 提及（保序去重）。
    pub skill_mentions: Vec<String>,
    /// `@file` 提及（保序去重）。
    pub file_mentions: Vec<FileMention>,
}
