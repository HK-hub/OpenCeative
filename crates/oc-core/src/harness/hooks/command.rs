//! 命令 Hook 执行器：JSON stdin、超时、环境白名单、脱敏、同步/后台执行与结果解析。

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use futures_util::future::join_all;
use serde_json::Value;

use crate::harness::memory::redact_secrets;

use super::background::BackgroundLimiter;
use super::context::HookContext;
use super::outcome::{HookOutcome, NamedHookOutcome};
use super::settings::{HookCommandConfig, HookExecutionMode, HookFailureMode, HooksSettings};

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
const DECISION_BLOCK: &str = "block";
const DECISION_ALLOW: &str = "allow";
const DECISION_RETRY: &str = "retry";
const DEFAULT_BLOCK_REASON: &str = "命令 Hook 返回 block";
const DEFAULT_RETRY_REASON: &str = "命令 Hook 请求重试";

/// 配置化命令 Hook 执行器：按 `hooks.commands` 匹配事件并运行。
#[derive(Clone, Default)]
pub struct CommandHookRunner {
    background: BackgroundLimiter,
}

impl CommandHookRunner {
    /// 创建命令 Hook 执行器。
    pub fn new() -> Self {
        Self::default()
    }

    pub(super) fn with_limiter(background: BackgroundLimiter) -> Self {
        Self { background }
    }

    /// 执行全部匹配的命令 Hook：阻塞命令并发运行并按配置顺序返回结果；
    /// 后台命令在 Tokio 任务中执行，不参与决策。
    pub async fn evaluate_async(
        &self,
        context: &HookContext,
        hooks: &HooksSettings,
    ) -> Vec<NamedHookOutcome> {
        let matched: Vec<HookCommandConfig> = hooks
            .commands
            .iter()
            .filter(|command| matches_command(command, context))
            .cloned()
            .collect();
        let mut pending = Vec::new();
        for command in matched {
            match command.mode {
                HookExecutionMode::Blocking => {
                    let context = context.clone();
                    pending.push(async move {
                        let name = format!("hook:{}", command.id);
                        let outcome = execute_one(&command, &context).await;
                        NamedHookOutcome { name, outcome }
                    });
                }
                HookExecutionMode::Background => {
                    self.spawn_background(command, context.clone(), hooks);
                }
            }
        }
        join_all(pending).await
    }

    fn spawn_background(
        &self,
        command: HookCommandConfig,
        context: HookContext,
        hooks: &HooksSettings,
    ) {
        let Some(slot) = self
            .background
            .try_acquire(hooks.max_background_tasks, context.event())
        else {
            tracing::warn!(hook = %command.id, "后台命令 Hook 超过并发上限，已丢弃本次执行");
            return;
        };
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            tracing::warn!(hook = %command.id, "无 Tokio 运行时，跳过后台命令 Hook");
            return;
        };
        handle.spawn(async move {
            let _slot = slot;
            let outcome = execute_one(&command, &context).await;
            if let Some(reason) = outcome.block_reason() {
                tracing::warn!(hook = %command.id, %reason, "后台命令 Hook 返回阻断判定，按观察模式忽略");
            } else {
                tracing::debug!(hook = %command.id, event = context.event().as_str(), "后台命令 Hook 完成");
            }
        });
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
    let Some(value) = context.match_value() else {
        return false;
    };
    regex::Regex::new(matcher).is_ok_and(|regex| regex.is_match(value))
}

async fn execute_one(command: &HookCommandConfig, context: &HookContext) -> HookOutcome {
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
        Some(EXIT_BLOCK) => HookOutcome::block(if stderr.trim().is_empty() {
            "命令 Hook 以退出码 2 阻断".to_owned()
        } else {
            redact_secrets(stderr.trim())
        }),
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

fn parse_stdout(stdout: &str) -> HookOutcome {
    let trimmed = stdout.trim();
    if trimmed.is_empty() {
        return HookOutcome::continue_();
    }
    let Ok(value) = serde_json::from_str::<Value>(trimmed) else {
        return HookOutcome::continue_();
    };
    let mut outcome = HookOutcome::continue_();
    let decision = value.get("decision").and_then(Value::as_str);
    let reason = value.get("reason").and_then(Value::as_str);
    match decision {
        Some(DECISION_BLOCK) => {
            let reason = reason.unwrap_or(DEFAULT_BLOCK_REASON);
            return HookOutcome::block(redact_secrets(reason));
        }
        Some(DECISION_ALLOW) => outcome = outcome.with_allow(),
        Some(DECISION_RETRY) => {
            let reason = reason.unwrap_or(DEFAULT_RETRY_REASON);
            outcome = outcome.with_retry(redact_secrets(reason));
        }
        _ => {}
    }
    let specific = value.get("hookSpecificOutput");
    if let Some(input) = specific
        .and_then(|output| output.get("updatedInput"))
        .or_else(|| value.get("updatedInput"))
    {
        outcome = outcome.with_updated_input(input.clone());
    }
    let updated_output = specific
        .and_then(|output| output.get("updatedOutput"))
        .or_else(|| specific.and_then(|output| output.get("updatedToolOutput")))
        .or_else(|| value.get("updatedOutput"));
    if let Some(output) = updated_output.and_then(Value::as_str) {
        outcome = outcome.with_updated_output(output.to_owned());
    }
    let additional = specific
        .and_then(|output| output.get("additionalContext"))
        .and_then(Value::as_str)
        .or_else(|| value.get("additionalContext").and_then(Value::as_str));
    if let Some(context) = additional {
        outcome = outcome.with_context(redact_secrets(context));
    }
    outcome
}

fn failure(command: &HookCommandConfig, reason: String) -> HookOutcome {
    let reason = redact_secrets(&reason);
    match command.failure_mode {
        HookFailureMode::Continue => {
            tracing::warn!(hook = %command.id, %reason, "命令 Hook 失败，按配置继续");
            HookOutcome::continue_()
        }
        HookFailureMode::Block => HookOutcome::block(reason),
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
