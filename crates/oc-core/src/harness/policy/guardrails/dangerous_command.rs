//! 危险命令护栏：拒绝破坏性程序与危险 shell 操作（结构化参数与 shell 字符串均检查）。

use oc_protocol::tools;
use serde_json::Value;

use super::super::ports::Guardrail;
use super::super::types::{PolicyDecision, PolicyInput};

const PROGRAM_ARGUMENT: &str = "program";
const ARGS_ARGUMENT: &str = "args";
const COMMAND_ARGUMENT: &str = "command";
const DENY_PROGRAMS: [&str; 10] = [
    "format",
    "mkfs",
    "shutdown",
    "reboot",
    "poweroff",
    "halt",
    "diskpart",
    "fdisk",
    "parted",
    "format.com",
];
const SHELL_PROGRAMS: [&str; 4] = ["cmd", "cmd.exe", "powershell", "powershell.exe"];
const NESTED_SHELL_PROGRAMS: [&str; 9] = [
    "cmd",
    "cmd.exe",
    "powershell",
    "powershell.exe",
    "pwsh",
    "pwsh.exe",
    "bash",
    "sh",
    "zsh",
];
const SHELL_WRAPPERS: [&str; 6] = ["sudo", "doas", "nohup", "time", "command", "exec"];
const NESTED_SHELL_FLAGS: [&str; 4] = ["/c", "-c", "-command", "-lc"];
const DANGEROUS_SHELL_TOKENS: [&str; 4] =
    ["remove-item", "format-volume", "clear-disk", "rmdir /s"];
const RM_PROGRAM: &str = "rm";
const RM_RECURSIVE_SHORT: char = 'r';
const RM_FORCE_SHORT: char = 'f';
const RM_RECURSIVE_LONG: &str = "--recursive";
const RM_FORCE_LONG: &str = "--force";
const RM_ROOT_TARGETS: [&str; 5] = ["/", "/*", "/.", "~", "$home"];
const WINDOWS_DELETE_PROGRAMS: [&str; 2] = ["del", "erase"];
const WINDOWS_RMDIR_PROGRAMS: [&str; 2] = ["rd", "rmdir"];
const POWERSHELL_DELETE_PROGRAMS: [&str; 1] = ["remove-item"];
const POWERSHELL_RECURSIVE_FLAGS: [&str; 2] = ["-recurse", "-r"];
const WINDOWS_SWITCH: char = '/';
const WINDOWS_RECURSIVE_SWITCH: &str = "/s";
const DD_PROGRAM: &str = "dd";
const DD_DEVICE_PREFIX: &str = "of=/dev/";
const MKFS_PREFIX: &str = "mkfs.";
const NO_PRESERVE_ROOT: &str = "--no-preserve-root";

/// 危险命令护栏：拒绝已知破坏性命令与危险 shell 调用。
#[derive(Debug, Default, Clone, Copy)]
pub struct DangerousCommandGuardrail;

impl Guardrail for DangerousCommandGuardrail {
    fn name(&self) -> &'static str {
        "dangerous_command"
    }

    fn check(&self, input: &PolicyInput) -> Option<PolicyDecision> {
        if input.tool_name != tools::RUN_COMMAND {
            return None;
        }
        let program = normalized_program(input);
        let args = normalized_args(input);
        deny_blocked_program(&program)
            .or_else(|| deny_rm_root(&program, &args))
            .or_else(|| deny_dangerous_shell(&program, &args))
            .or_else(|| deny_dangerous_command_string(input))
    }
}

fn normalized_program(input: &PolicyInput) -> String {
    input
        .arguments
        .get(PROGRAM_ARGUMENT)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_lowercase()
}

fn normalized_args(input: &PolicyInput) -> Vec<String> {
    input
        .arguments
        .get(ARGS_ARGUMENT)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_ascii_lowercase)
                .collect()
        })
        .unwrap_or_default()
}

fn deny_blocked_program(program: &str) -> Option<PolicyDecision> {
    DENY_PROGRAMS
        .iter()
        .find(|blocked| **blocked == program)
        .map(|blocked| {
            PolicyDecision::deny(format!("程序 {blocked} 属于高破坏性命令，策略禁止执行"))
        })
}

fn deny_rm_root(program: &str, args: &[String]) -> Option<PolicyDecision> {
    let recursive = args
        .iter()
        .any(|arg| is_rm_flag(arg, RM_RECURSIVE_SHORT, RM_RECURSIVE_LONG));
    let forced = args
        .iter()
        .any(|arg| is_rm_flag(arg, RM_FORCE_SHORT, RM_FORCE_LONG));
    let root = args
        .iter()
        .any(|arg| RM_ROOT_TARGETS.contains(&arg.as_str()));
    (program == RM_PROGRAM && recursive && forced && root)
        .then(|| PolicyDecision::deny("禁止递归删除根目录"))
}

fn deny_dangerous_shell(program: &str, args: &[String]) -> Option<PolicyDecision> {
    if !SHELL_PROGRAMS.contains(&program) {
        return None;
    }
    let joined = args.join(" ");
    DANGEROUS_SHELL_TOKENS
        .iter()
        .any(|marker| joined.contains(marker))
        .then(|| PolicyDecision::deny("shell 命令包含危险删除/格式化操作"))
}

fn deny_dangerous_command_string(input: &PolicyInput) -> Option<PolicyDecision> {
    let command = input
        .arguments
        .get(COMMAND_ARGUMENT)
        .and_then(Value::as_str)?;
    let lower = command.to_ascii_lowercase();
    for segment in split_shell_segments(&lower) {
        if let Some(reason) = inspect_segment(&segment) {
            return Some(PolicyDecision::deny(reason));
        }
    }
    None
}

fn split_shell_segments(command: &str) -> Vec<Vec<String>> {
    let mut segments = Vec::new();
    let mut current: Vec<String> = Vec::new();
    let mut token = String::new();
    for character in command.chars() {
        if matches!(character, ';' | '&' | '|' | '\n' | '\r' | '(' | ')' | '`') {
            push_token(&mut current, &mut token);
            if !current.is_empty() {
                segments.push(std::mem::take(&mut current));
            }
            continue;
        }
        if character.is_whitespace() {
            push_token(&mut current, &mut token);
            continue;
        }
        token.push(character);
    }
    push_token(&mut current, &mut token);
    if !current.is_empty() {
        segments.push(current);
    }
    segments
}

fn push_token(tokens: &mut Vec<String>, token: &mut String) {
    if token.is_empty() {
        return;
    }
    let cleaned = token.trim_matches(['"', '\'']).trim().to_owned();
    token.clear();
    if !cleaned.is_empty() {
        tokens.push(cleaned);
    }
}

fn inspect_segment(segment: &[String]) -> Option<String> {
    let start = command_start_index(segment)?;
    let tokens = &segment[start..];
    let program = program_name(&tokens[0]);
    if is_blocked_program(&program) {
        return Some(format!(
            "shell 命令包含高破坏性程序 {program}，策略禁止执行"
        ));
    }
    let args = &tokens[1..];
    if let Some(reason) = inspect_nested_shell(&program, args) {
        return Some(reason);
    }
    inspect_program_args(&program, args)
}

fn is_blocked_program(program: &str) -> bool {
    DENY_PROGRAMS.contains(&program) || program.starts_with(MKFS_PREFIX)
}

fn inspect_nested_shell(program: &str, args: &[String]) -> Option<String> {
    if !NESTED_SHELL_PROGRAMS.contains(&program) {
        return None;
    }
    let flag_index = args
        .iter()
        .position(|token| NESTED_SHELL_FLAGS.contains(&token.as_str()))?;
    let nested = args[flag_index + 1..].join(" ");
    split_shell_segments(&nested)
        .iter()
        .find_map(|segment| inspect_segment(segment))
}

fn inspect_program_args(program: &str, args: &[String]) -> Option<String> {
    if program == RM_PROGRAM {
        return inspect_rm(args);
    }
    if WINDOWS_DELETE_PROGRAMS.contains(&program) {
        return args
            .iter()
            .any(|arg| is_windows_recursive(arg))
            .then(|| "shell 命令包含递归删除操作（del /s），策略禁止执行".to_owned());
    }
    if WINDOWS_RMDIR_PROGRAMS.contains(&program) {
        return args
            .iter()
            .any(|arg| is_windows_recursive(arg) || arg == "/q")
            .then(|| "shell 命令包含递归删除目录操作，策略禁止执行".to_owned());
    }
    if POWERSHELL_DELETE_PROGRAMS.contains(&program) {
        return args
            .iter()
            .any(|arg| POWERSHELL_RECURSIVE_FLAGS.contains(&arg.as_str()))
            .then(|| "PowerShell 递归删除命令被策略禁止".to_owned());
    }
    if program == DD_PROGRAM {
        return args
            .iter()
            .any(|arg| arg.starts_with(DD_DEVICE_PREFIX))
            .then(|| "dd 命令禁止直接写入块设备".to_owned());
    }
    if args.iter().any(|arg| arg == NO_PRESERVE_ROOT) {
        return Some("命令包含 --no-preserve-root，策略禁止执行".to_owned());
    }
    None
}

fn command_start_index(segment: &[String]) -> Option<usize> {
    let mut index = 0;
    while index < segment.len() {
        let token = &segment[index];
        if token.contains('=') && !token.starts_with('-') {
            index += 1;
            continue;
        }
        if SHELL_WRAPPERS.contains(&token.as_str()) {
            index += 1;
            continue;
        }
        return Some(index);
    }
    None
}

fn inspect_rm(args: &[String]) -> Option<String> {
    let recursive = args
        .iter()
        .any(|arg| is_rm_flag(arg, RM_RECURSIVE_SHORT, RM_RECURSIVE_LONG));
    let force = args
        .iter()
        .any(|arg| is_rm_flag(arg, RM_FORCE_SHORT, RM_FORCE_LONG));
    let root = args
        .iter()
        .any(|arg| RM_ROOT_TARGETS.contains(&arg.as_str()));
    if args.iter().any(|arg| arg == NO_PRESERVE_ROOT) {
        return Some("命令包含 --no-preserve-root，策略禁止执行".to_owned());
    }
    (recursive && force && root).then(|| "禁止递归强制删除根目录或用户主目录".to_owned())
}

fn is_rm_flag(arg: &str, short: char, long: &str) -> bool {
    if arg == long {
        return true;
    }
    arg.starts_with('-')
        && !arg.starts_with("--")
        && arg.chars().skip(1).any(|character| character == short)
}

fn is_windows_recursive(arg: &str) -> bool {
    arg == WINDOWS_RECURSIVE_SWITCH
        || (arg.starts_with(WINDOWS_SWITCH) && arg.len() == 2 && arg.chars().nth(1) == Some('s'))
}

fn program_name(token: &str) -> String {
    let normalized = token.replace('\\', "/");
    let base = normalized.rsplit('/').next().unwrap_or(normalized.as_str());
    base.strip_suffix(".exe").unwrap_or(base).to_owned()
}
