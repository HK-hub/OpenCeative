//! 危险命令护栏：拒绝破坏性程序与危险 shell 操作。

use oc_protocol::tools;
use serde_json::Value;

use super::super::ports::Guardrail;
use super::super::types::{PolicyDecision, PolicyInput};

const PROGRAM_ARGUMENT: &str = "program";
const ARGS_ARGUMENT: &str = "args";
const DENY_PROGRAMS: [&str; 9] = [
    "format", "mkfs", "shutdown", "reboot", "poweroff", "halt", "diskpart", "fdisk", "parted",
];
const SHELL_PROGRAMS: [&str; 4] = ["cmd", "cmd.exe", "powershell", "powershell.exe"];
const DANGEROUS_SHELL_TOKENS: [&str; 4] =
    ["remove-item", "format-volume", "clear-disk", "rmdir /s"];
const RM_PROGRAM: &str = "rm";
const RM_FORCE_FLAGS: [&str; 2] = ["-rf", "-fr"];
const RM_ROOT_TARGETS: [&str; 2] = ["/", "/*"];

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
    let forced = args
        .iter()
        .any(|arg| RM_FORCE_FLAGS.contains(&arg.as_str()));
    let root = args
        .iter()
        .any(|arg| RM_ROOT_TARGETS.contains(&arg.as_str()));
    (program == RM_PROGRAM && forced && root).then(|| PolicyDecision::deny("禁止递归删除根目录"))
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
