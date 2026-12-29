//! 命令 Hook 执行器：JSON stdin、超时、环境白名单、脱敏与决策解析。

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use crate::harness::memory::redact_secrets;
use crate::harness::settings::SettingsProvider;

use super::settings::{HookCommandConfig, HookFailureMode};
use super::types::{HookContext, HookDecision};

const EXIT_BLOCK: i32 = 2;
const BASE_ENV_KEYS: [&str; 12] = [
    "PATH",
    "PATHEXT",
    "SYSTEMROOT",
    "WINDIR",
    "COMSPEC",
    "HOME",
    "USERPROFILE",
    "TEMP",
    "TMP",
    "LANG",
    "LC_ALL",
    "NO_COLOR",
];
const TRUNCATED_SUFFIX: &str = "...[Hook 输出已截断]";

/// 从设置快照读取 `hooks.commands` 并按事件执行。
pub struct CommandHookRunner {
    settings: Arc<dyn SettingsProvider>,
}

impl CommandHookRunner {
    /// 创建命令 Hook 执行器。
    pub fn new(settings: Arc<dyn SettingsProvider>) -> Self {
        Self { settings }
    }

    /// 执行全部匹配的命令 Hook；首个阻断短路，其余注上下文按顺序合并。
    pub async fn evaluate(&self, context: &HookContext) -> HookDecision {
        let snapshot = self.settings.snapshot();
        let mut injected = Vec::new();
        for command in snapshot
            .hooks
            .commands
            .iter()
            .filter(|command| matches_command(command, context))
        {
            match execute_one(command, context).await {
                HookDecision::Continue => {}
                HookDecision::Block { reason } => {
                    return HookDecision::Block {
                        reason: format!("[hook:{}] {reason}", command.id),
                    };
                }
                HookDecision::Inject { context } => {
                    let trimmed = context.trim();
                    if !trimmed.is_empty() {
                        injected.push(format!("[hook:{}]\n{trimmed}", command.id));
                    }
                }
            }
        }
        if injected.is_empty() {
            HookDecision::Continue
        } else {
            HookDecision::Inject {
                context: injected.join("\n\n"),
            }
        }
    }
}

fn matches_command(command: &HookCommandConfig, context: &HookContext) -> bool {
    if !command.enabled {
        return false;
    }
    let Ok(events) = command.parsed_events() else {
        return false;
    };
    if !events.contains(&context.event()) {
        return false;
    }
    let Some(matcher) = &command.matcher else {
        return true;
    };
    let Some(tool) = context.tool_name() else {
        return false;
    };
    regex::Regex::new(matcher).is_ok_and(|regex| regex.is_match(tool))
}

async fn execute_one(command: &HookCommandConfig, context: &HookContext) -> HookDecision {
    let input = match serde_json::to_vec(&context.to_json()) {
        Ok(input) => input,
        Err(error) => return failure(command, format!("序列化 Hook 输入失败：{error}")),
    };
    let mut process = tokio::process::Command::new(&command.command[0]);
    process.args(&command.command[1..]);
    process.stdin(Stdio::piped());
    process.stdout(Stdio::piped());
    process.stderr(Stdio::piped());
    process.kill_on_drop(true);
    process.env_clear();
    apply_base_env(&mut process);
    for (key, value) in &command.env {
        process.env(key, value);
    }
    if let Some(cwd) = &command.cwd {
        process.current_dir(PathBuf::from(context.scope().cwd()).join(cwd));
    } else {
        process.current_dir(context.scope().cwd());
    }
    let mut child = match process.spawn() {
        Ok(child) => child,
        Err(error) => return failure(command, format!("启动命令 Hook 失败：{error}")),
    };
    if let Some(mut stdin) = child.stdin.take() {
        use tokio::io::AsyncWriteExt;
        let _ = stdin.write_all(&input).await;
        let _ = stdin.shutdown().await;
    }
    let output = match tokio::time::timeout(
        Duration::from_millis(command.timeout_ms),
        child.wait_with_output(),
    )
    .await
    {
        Ok(Ok(output)) => output,
        Ok(Err(error)) => return failure(command, format!("等待命令 Hook 失败：{error}")),
        Err(_) => return failure(command, "命令 Hook 超时".to_owned()),
    };
    let stdout = decode_limited(&output.stdout, command.max_output_bytes);
    let stderr = decode_limited(&output.stderr, command.max_output_bytes);
    match output.status.code() {
        Some(0) => parse_stdout(&stdout),
        Some(EXIT_BLOCK) => HookDecision::Block {
            reason: if stderr.trim().is_empty() {
                "命令 Hook 以退出码 2 阻断".to_owned()
            } else {
                redact_secrets(stderr.trim())
            },
        },
        Some(code) => failure(command, format!("命令 Hook 退出码 {code}")),
        None => failure(command, "命令 Hook 被信号终止".to_owned()),
    }
}

fn apply_base_env(process: &mut tokio::process::Command) {
    for key in BASE_ENV_KEYS {
        if let Some(value) = std::env::var_os(key) {
            process.env(key, value);
        }
    }
}

fn parse_stdout(stdout: &str) -> HookDecision {
    let trimmed = stdout.trim();
    if trimmed.is_empty() {
        return HookDecision::Continue;
    }
    let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed) else {
        return HookDecision::Continue;
    };
    let decision = value.get("decision").and_then(serde_json::Value::as_str);
    if decision == Some("block") {
        let reason = value
            .get("reason")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("命令 Hook 返回 block");
        return HookDecision::Block {
            reason: redact_secrets(reason),
        };
    }
    let additional = value
        .get("additionalContext")
        .and_then(serde_json::Value::as_str)
        .or_else(|| {
            value
                .get("hookSpecificOutput")
                .and_then(|output| output.get("additionalContext"))
                .and_then(serde_json::Value::as_str)
        });
    match additional {
        Some(context) if !context.trim().is_empty() => HookDecision::Inject {
            context: redact_secrets(context),
        },
        _ => HookDecision::Continue,
    }
}

fn failure(command: &HookCommandConfig, reason: String) -> HookDecision {
    let reason = redact_secrets(&reason);
    match command.failure_mode {
        HookFailureMode::Continue => {
            tracing::warn!(hook = %command.id, %reason, "命令 Hook 失败，按配置继续");
            HookDecision::Continue
        }
        HookFailureMode::Block => HookDecision::Block { reason },
    }
}

fn decode_limited(bytes: &[u8], limit: usize) -> String {
    let text = String::from_utf8_lossy(bytes);
    if text.len() <= limit {
        return text.into_owned();
    }
    let mut boundary = limit;
    while boundary > 0 && !text.is_char_boundary(boundary) {
        boundary -= 1;
    }
    let mut truncated = text[..boundary].to_owned();
    truncated.push_str(TRUNCATED_SUFFIX);
    truncated
}
