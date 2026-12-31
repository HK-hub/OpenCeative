//! `run_command` 参数级并发安全分类：只读命令白名单与保守 shell 语法拒绝。
//!
//! 该分类只用于调度器决定是否可与其他调用并发，不替代策略/审批/沙箱；
//! 任何未知或无法证明安全的参数都返回 `false`（fail-closed）。

use serde::Deserialize;
use serde_json::Value;

/// 只读命令白名单；新增命令必须同时评估其全部 flag 的副作用。
const READ_ONLY_COMMANDS: &[&str] = &[
    "grep", "rg", "cat", "head", "tail", "wc", "ls", "pwd", "which", "file", "stat", "du", "df",
];
/// `rg` 中会执行外部命令或解压执行器的危险长选项。
const RG_DENIED_LONG_FLAGS: &[&str] = &["--pre", "--pre-glob", "--hostname-bin", "--search-zip"];
/// `rg` 中会启用解压执行器的危险短选项前缀（含组合短选项）。
const RG_DENIED_SHORT_PREFIXES: &[&str] = &["-z"];
/// `command` 模式拒绝的 shell 元字符/引号/展开符；复杂语法全部视为不安全。
const SHELL_META_CHARS: &[char] = &[
    '|', '&', ';', '<', '>', '(', ')', '$', '`', '"', '\'', '\\', '*', '?', '[', ']', '{', '}',
    '~', '#', '!', '^', '%',
];

#[derive(Debug, Deserialize)]
struct ConcurrencyArgs {
    #[serde(default)]
    program: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    command: Option<String>,
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    stdin: Option<Value>,
}

/// 判断一次 `run_command` 调用在当前参数下是否可并发执行。
pub(super) fn is_concurrency_safe(arguments: &Value) -> bool {
    let Ok(arguments) = serde_json::from_value::<ConcurrencyArgs>(arguments.clone()) else {
        return false;
    };
    if arguments.stdin.is_some() {
        return false;
    }
    if arguments.mode.as_deref().is_some_and(|mode| mode != "pipe") {
        return false;
    }
    match (arguments.program, arguments.command) {
        (Some(program), None) => program_is_read_only(&program, &arguments.args),
        (None, Some(command)) => command_is_read_only(&command),
        (Some(_), Some(_)) | (None, None) => false,
    }
}

fn program_is_read_only(program: &str, args: &[String]) -> bool {
    let Some(command) = normalized_command(program) else {
        return false;
    };
    if !READ_ONLY_COMMANDS.contains(&command.as_str()) {
        return false;
    }
    !has_denied_flag(&command, args)
}

fn command_is_read_only(command: &str) -> bool {
    if command.is_empty()
        || command
            .chars()
            .any(|character| character.is_control() || SHELL_META_CHARS.contains(&character))
    {
        return false;
    }
    let tokens: Vec<&str> = command.split_ascii_whitespace().collect();
    let Some((program, args)) = tokens.split_first() else {
        return false;
    };
    let Some(command) = normalized_command(program) else {
        return false;
    };
    if !READ_ONLY_COMMANDS.contains(&command.as_str()) {
        return false;
    }
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    !has_denied_flag(&command, &args)
}

fn normalized_command(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains(['/', '\\']) {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    Some(lower.strip_suffix(".exe").unwrap_or(&lower).to_owned())
}

fn has_denied_flag(command: &str, args: &[String]) -> bool {
    if command != "rg" {
        return false;
    }
    args.iter().any(|arg| {
        RG_DENIED_LONG_FLAGS
            .iter()
            .any(|flag| arg == flag || arg.starts_with(&format!("{flag}=")))
            || RG_DENIED_SHORT_PREFIXES
                .iter()
                .any(|prefix| arg.starts_with(prefix))
    })
}
