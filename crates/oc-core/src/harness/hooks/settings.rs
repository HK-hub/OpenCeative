//! 命令 Hook 配置：显式 opt-in、argv 化、超时、环境白名单与输出上限。

use std::collections::BTreeMap;
use std::path::Component;

use serde::{Deserialize, Serialize};

use super::event::HookEvent;

/// 单个 Harness 允许配置的命令 Hook 数量上限。
pub const MAX_HOOK_COMMANDS: usize = 32;
/// 命令 Hook 默认超时（毫秒）。
pub const DEFAULT_HOOK_TIMEOUT_MS: u64 = 10_000;
/// 命令 Hook 最大超时（毫秒）。
pub const MAX_HOOK_TIMEOUT_MS: u64 = 600_000;
/// 命令 Hook 默认输出上限（字节）。
pub const DEFAULT_HOOK_MAX_OUTPUT_BYTES: usize = 64 * 1024;
/// 命令 Hook 最大输出上限（字节）。
pub const MAX_HOOK_MAX_OUTPUT_BYTES: usize = 1024 * 1024;
/// Hook id 最大字符数。
pub const MAX_HOOK_ID_CHARS: usize = 64;
/// Hook argv 最大项数。
pub const MAX_HOOK_ARGV_ITEMS: usize = 64;
/// Hook 单个参数最大字符数。
pub const MAX_HOOK_ARG_CHARS: usize = 4_096;
/// 进程内监听器默认超时（毫秒）。
pub const DEFAULT_HOOK_LISTENER_TIMEOUT_MS: u64 = 10_000;
/// 进程内监听器最大超时（毫秒）。
pub const MAX_HOOK_LISTENER_TIMEOUT_MS: u64 = 600_000;
/// Hook 附加注入上下文的默认单条字符上限。
pub const DEFAULT_HOOK_MAX_CONTEXT_CHARS: usize = 16_000;
/// Hook 附加注入上下文的最大字符上限。
pub const MAX_HOOK_MAX_CONTEXT_CHARS: usize = 1_000_000;
/// Stop Hook 反馈的默认字符上限。
pub const DEFAULT_HOOK_STOP_FEEDBACK_MAX_CHARS: usize = 4_000;
/// Stop Hook 反馈的最大字符上限。
pub const MAX_HOOK_STOP_FEEDBACK_MAX_CHARS: usize = 100_000;
/// 后台 Hook 任务默认并发上限。
pub const DEFAULT_HOOK_MAX_BACKGROUND_TASKS: usize = 16;
/// 后台 Hook 任务最大并发上限。
pub const MAX_HOOK_MAX_BACKGROUND_TASKS: usize = 256;
/// RequestFinish Hook 默认最大重试次数。
pub const DEFAULT_HOOK_REQUEST_FINISH_MAX_RETRIES: u32 = 1;
/// RequestFinish Hook 最大重试次数上限。
pub const MAX_HOOK_REQUEST_FINISH_MAX_RETRIES: u32 = 5;

const FAILURE_CONTINUE: &str = "continue";
const FAILURE_BLOCK: &str = "block";
const MODE_BLOCKING: &str = "blocking";
const MODE_BACKGROUND: &str = "background";

/// 监听器/命令 Hook 执行模式。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HookExecutionMode {
    /// 阻塞式：参与本次事件决策与聚合。
    #[default]
    Blocking,
    /// 后台式：作为后台任务执行，不阻塞主流程且结果不参与决策。
    Background,
}

impl HookExecutionMode {
    /// 解析配置字符串。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            MODE_BLOCKING => Some(Self::Blocking),
            MODE_BACKGROUND => Some(Self::Background),
            _ => None,
        }
    }

    /// 稳定配置字符串。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Blocking => MODE_BLOCKING,
            Self::Background => MODE_BACKGROUND,
        }
    }
}

/// 命令 Hook 失败（超时、启动失败或非 0/2 退出码）时的策略。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HookFailureMode {
    /// 记录并继续（默认，避免外部命令故障阻断本地任务）。
    #[default]
    Continue,
    /// 按阻断处理（失败即 fail closed）。
    Block,
}

impl HookFailureMode {
    /// 解析配置字符串。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            FAILURE_CONTINUE => Some(Self::Continue),
            FAILURE_BLOCK => Some(Self::Block),
            _ => None,
        }
    }

    /// 稳定配置字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Continue => FAILURE_CONTINUE,
            Self::Block => FAILURE_BLOCK,
        }
    }
}

/// 单条命令 Hook 配置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HookCommandConfig {
    /// 稳定标识，用于日志与阻断前缀。
    pub id: String,
    /// 是否启用；默认 false，必须显式 opt-in。
    pub enabled: bool,
    /// 订阅的事件名（例如 `PreToolUse`、`SessionStart`）。
    pub events: Vec<String>,
    /// 工具事件的可选正则匹配（仅匹配 `tool_name`）。
    pub matcher: Option<String>,
    /// 直接执行的 argv；禁止 shell 字符串拼接。
    pub command: Vec<String>,
    /// 单次执行超时（毫秒）。
    pub timeout_ms: u64,
    /// 相对会话 cwd 的工作目录覆写；禁止绝对路径与 `..`。
    pub cwd: Option<String>,
    /// 显式注入的环境变量；不会继承其余父进程环境。
    pub env: BTreeMap<String, String>,
    /// 命令失败时的处理策略。
    pub failure_mode: HookFailureMode,
    /// stdout/stderr 保留的最大字节数。
    pub max_output_bytes: usize,
    /// 执行模式：阻塞式参与决策；后台式不阻塞主流程。
    pub mode: HookExecutionMode,
}

impl Default for HookCommandConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            enabled: false,
            events: Vec::new(),
            matcher: None,
            command: Vec::new(),
            timeout_ms: DEFAULT_HOOK_TIMEOUT_MS,
            cwd: None,
            env: BTreeMap::new(),
            failure_mode: HookFailureMode::Continue,
            max_output_bytes: DEFAULT_HOOK_MAX_OUTPUT_BYTES,
            mode: HookExecutionMode::Blocking,
        }
    }
}

impl HookCommandConfig {
    /// 返回配置订阅的合法事件集合；未知事件在校验阶段拒绝。
    pub fn parsed_events(&self) -> Result<Vec<HookEvent>, String> {
        let mut parsed = Vec::with_capacity(self.events.len());
        for raw in &self.events {
            let event = HookEvent::parse(raw)
                .ok_or_else(|| format!("hook {} 包含未知事件：{raw}", self.id))?;
            if !parsed.contains(&event) {
                parsed.push(event);
            }
        }
        Ok(parsed)
    }

    fn validate(&self) -> Result<(), String> {
        if self.id.trim().is_empty() || self.id.chars().count() > MAX_HOOK_ID_CHARS {
            return Err("hook id 不能为空且长度不能超过 64".to_owned());
        }
        if !self
            .id
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-'))
        {
            return Err(format!(
                "hook id 仅允许字母、数字、下划线与连字符：{}",
                self.id
            ));
        }
        if !self.enabled {
            return Ok(());
        }
        if self.events.is_empty() {
            return Err(format!("hook {} 必须声明至少一个事件", self.id));
        }
        self.parsed_events()?;
        if let Some(matcher) = &self.matcher
            && regex::Regex::new(matcher).is_err()
        {
            return Err(format!("hook {} matcher 不是合法正则", self.id));
        }
        if self.command.is_empty() {
            return Err(format!("hook {} command 不能为空", self.id));
        }
        if self.command.len() > MAX_HOOK_ARGV_ITEMS {
            return Err(format!(
                "hook {} argv 最多 {MAX_HOOK_ARGV_ITEMS} 项",
                self.id
            ));
        }
        for argument in &self.command {
            if argument.chars().count() > MAX_HOOK_ARG_CHARS || argument.contains('\0') {
                return Err(format!("hook {} argv 参数非法", self.id));
            }
        }
        if self.command[0].trim().is_empty() {
            return Err(format!("hook {} 可执行文件不能为空", self.id));
        }
        if self.timeout_ms == 0 || self.timeout_ms > MAX_HOOK_TIMEOUT_MS {
            return Err(format!(
                "hook {} timeout_ms 必须在 1..={MAX_HOOK_TIMEOUT_MS} 范围内",
                self.id
            ));
        }
        if self.max_output_bytes == 0 || self.max_output_bytes > MAX_HOOK_MAX_OUTPUT_BYTES {
            return Err(format!(
                "hook {} max_output_bytes 必须在 1..={MAX_HOOK_MAX_OUTPUT_BYTES} 范围内",
                self.id
            ));
        }
        if let Some(cwd) = &self.cwd {
            validate_relative_cwd(cwd).map_err(|error| format!("hook {}：{error}", self.id))?;
        }
        for (key, value) in &self.env {
            if key.is_empty()
                || !key
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || character == '_')
                || value.contains(['\r', '\n', '\0'])
            {
                return Err(format!("hook {} 环境变量非法：{key}", self.id));
            }
        }
        Ok(())
    }
}

/// Hook 配置集合。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HooksSettings {
    /// 命令 Hook 列表。
    pub commands: Vec<HookCommandConfig>,
    /// Hook 总开关。
    pub enabled: bool,
    /// 阻塞监听器是否并行执行。
    pub parallel_listeners: bool,
    /// 后台监听器/命令 Hook 并发上限。
    pub max_background_tasks: usize,
    /// 单条 Hook 注上下文的字符上限（超出截断）。
    pub max_context_chars: usize,
    /// 进程内监听器单次事件执行超时（毫秒）。
    pub listener_timeout_ms: u64,
    /// 进程内监听器超时后的处理策略。
    pub listener_failure_mode: HookFailureMode,
    /// Stop Hook 反馈注入模型前的最大字符数。
    pub stop_feedback_max_chars: usize,
    /// RequestFinish Hook 在同一逻辑 Step 内允许要求重试的最大次数（0..=5）。
    pub request_finish_max_retries: u32,
}

impl Default for HooksSettings {
    fn default() -> Self {
        Self {
            commands: Vec::new(),
            enabled: true,
            parallel_listeners: true,
            max_background_tasks: DEFAULT_HOOK_MAX_BACKGROUND_TASKS,
            max_context_chars: DEFAULT_HOOK_MAX_CONTEXT_CHARS,
            listener_timeout_ms: DEFAULT_HOOK_LISTENER_TIMEOUT_MS,
            listener_failure_mode: HookFailureMode::Continue,
            stop_feedback_max_chars: DEFAULT_HOOK_STOP_FEEDBACK_MAX_CHARS,
            request_finish_max_retries: DEFAULT_HOOK_REQUEST_FINISH_MAX_RETRIES,
        }
    }
}

impl HooksSettings {
    /// 校验数量、唯一 id、事件、正则与安全边界。
    pub fn validate(&self) -> Result<(), String> {
        if self.commands.len() > MAX_HOOK_COMMANDS {
            return Err(format!(
                "命令 Hook 数量 {} 超过上限 {MAX_HOOK_COMMANDS}",
                self.commands.len()
            ));
        }
        let mut seen = std::collections::BTreeSet::new();
        for command in &self.commands {
            command.validate()?;
            if !seen.insert(command.id.as_str()) {
                return Err(format!("命令 Hook id 重复：{}", command.id));
            }
        }
        if self.max_background_tasks == 0
            || self.max_background_tasks > MAX_HOOK_MAX_BACKGROUND_TASKS
        {
            return Err(format!(
                "hooks.max_background_tasks 必须在 1..={MAX_HOOK_MAX_BACKGROUND_TASKS} 范围内"
            ));
        }
        if self.max_context_chars == 0 || self.max_context_chars > MAX_HOOK_MAX_CONTEXT_CHARS {
            return Err(format!(
                "hooks.max_context_chars 必须在 1..={MAX_HOOK_MAX_CONTEXT_CHARS} 范围内"
            ));
        }
        if self.listener_timeout_ms == 0 || self.listener_timeout_ms > MAX_HOOK_LISTENER_TIMEOUT_MS
        {
            return Err(format!(
                "hooks.listener_timeout_ms 必须在 1..={MAX_HOOK_LISTENER_TIMEOUT_MS} 范围内"
            ));
        }
        if self.stop_feedback_max_chars == 0
            || self.stop_feedback_max_chars > MAX_HOOK_STOP_FEEDBACK_MAX_CHARS
        {
            return Err(format!(
                "hooks.stop_feedback_max_chars 必须在 1..={MAX_HOOK_STOP_FEEDBACK_MAX_CHARS} 范围内"
            ));
        }
        if self.request_finish_max_retries > MAX_HOOK_REQUEST_FINISH_MAX_RETRIES {
            return Err(format!(
                "hooks.request_finish_max_retries 必须在 0..={MAX_HOOK_REQUEST_FINISH_MAX_RETRIES} 范围内"
            ));
        }
        Ok(())
    }
}

fn validate_relative_cwd(raw: &str) -> Result<(), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("cwd 不能为空字符串".to_owned());
    }
    let path = std::path::Path::new(trimmed);
    if path.is_absolute() {
        return Err("cwd 必须是相对会话工作目录的路径".to_owned());
    }
    for component in path.components() {
        if matches!(
            component,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        ) {
            return Err("cwd 禁止包含 ..、根目录或盘符前缀".to_owned());
        }
    }
    Ok(())
}
