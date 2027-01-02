//! Harness 设置校验错误。

use oc_agent::AgentSettingsError;

use crate::harness::execution::{
    MAX_PTY_CAPTURE_BYTES, MAX_TERMINAL_DIMENSION, MIN_PTY_CAPTURE_BYTES,
};
use crate::harness::policy::PermissionSettingsError;
use crate::harness::recovery::RecoverySettingsError;
use crate::harness::telemetry::OtelSettingsError;
use crate::harness::terminal::MAX_TERMINAL_SHELL_PATH_CHARS;
use crate::harness::web::WebSearchSettingsError;

use super::constants::{
    MAX_PARALLEL_TOOL_CALLS, MAX_STOP_HOOK_BLOCK_CAP, MAX_TOOL_RESULT_KEEP_RECENT,
    MAX_TOOL_RESULT_PRUNE_CHARS,
};

/// HarnessSettings 校验失败的原因。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HarnessSettingsError {
    /// 默认模型标识为空。
    #[error("default_model 不能为空")]
    EmptyDefaultModel,
    /// 系统提示词模板标识为空。
    #[error("prompt_template 不能为空")]
    EmptyPromptTemplate,
    /// Agent 预算设置无效。
    #[error("Agent 预算设置无效：{0}")]
    Agent(#[from] AgentSettingsError),
    /// 命令超时未配置。
    #[error("command_timeout_ms 必须大于 0")]
    ZeroCommandTimeout,
    /// PTY 默认终端尺寸无效。
    #[error("command_pty_{0} 必须在 1..={MAX_TERMINAL_DIMENSION} 范围内")]
    InvalidCommandPtyDimension(&'static str),
    /// PTY 输出捕获上限无效。
    #[error(
        "command_pty_max_capture_bytes 必须在 {MIN_PTY_CAPTURE_BYTES}..={MAX_PTY_CAPTURE_BYTES} 字节范围内"
    )]
    InvalidCommandPtyCaptureLimit,
    /// 终端 shell 路径无效。
    #[error(
        "command_shell_path 不能为空、不能包含控制字符、长度不能超过 {MAX_TERMINAL_SHELL_PATH_CHARS}，且带目录时必须是绝对路径"
    )]
    InvalidCommandShellPath,
    /// 文件读取上限无效。
    #[error("max_file_read_bytes 必须大于 0")]
    ZeroFileReadLimit,
    /// 工具输出上限无效。
    #[error("max_tool_output_chars 必须大于 0")]
    ZeroToolOutputLimit,
    /// 目录列举上限无效。
    #[error("max_list_entries 必须大于 0")]
    ZeroListEntryLimit,
    /// 上下文窗口必须大于输出预留。
    #[error("context_window_tokens 必须大于 reserve_tokens")]
    InvalidContextWindow,
    /// 保留预算必须大于 0 且小于有效上下文窗口。
    #[error("keep_recent_tokens 必须大于 0 且小于有效上下文窗口")]
    InvalidKeepRecentTokens,
    /// 压缩输入上限无效。
    #[error("max_compaction_input_chars 必须大于 0")]
    ZeroCompactionInputLimit,
    /// 压缩模型标识无效。
    #[error("compaction_model 必须非空、无控制字符且长度不超过 256")]
    InvalidCompactionModel,
    /// 工具结果裁剪保留条数无效。
    #[error("tool_result_keep_recent 必须在 1..={MAX_TOOL_RESULT_KEEP_RECENT} 范围内")]
    InvalidToolResultKeepRecent,
    /// 工具结果裁剪字符阈值无效。
    #[error("tool_result_prune_chars 不能超过 {MAX_TOOL_RESULT_PRUNE_CHARS}")]
    InvalidToolResultPruneChars,
    /// Web 抓取配置无效。
    #[error("Web 抓取配置无效：{0}")]
    InvalidWebFetch(&'static str),
    /// Web 搜索配置无效。
    #[error("Web 搜索配置无效：{0}")]
    WebSearch(#[from] WebSearchSettingsError),
    /// 记忆配置无效。
    #[error("记忆配置无效：{0}")]
    Memory(String),
    /// 工具并发上限无效。
    #[error("max_parallel_tool_calls 必须在 1..={MAX_PARALLEL_TOOL_CALLS} 范围内")]
    InvalidParallelToolCalls,
    /// Stop Hook 续跑上限无效。
    #[error("stop_hook_block_cap 必须在 1..={MAX_STOP_HOOK_BLOCK_CAP} 范围内")]
    InvalidStopHookBlockCap,
    /// 技能配置无效。
    #[error("技能配置无效：{0}")]
    Skills(String),
    /// 后台任务配置无效。
    #[error("后台任务配置无效：{0}")]
    Background(String),
    /// 子代理配置无效。
    #[error("子代理配置无效：{0}")]
    Subagent(String),
    /// Cron 定时任务配置无效。
    #[error("Cron 配置无效：{0}")]
    Cron(String),
    /// Sidecar 配置无效。
    #[error("Sidecar 配置无效：{0}")]
    Sidecar(String),
    /// Agent Teams 配置无效。
    #[error("Agent Teams 配置无效：{0}")]
    Team(String),
    /// MCP 配置无效。
    #[error("MCP 配置无效：{0}")]
    Mcp(String),
    /// Outbox 配置无效。
    #[error("Outbox 配置无效：{0}")]
    Outbox(String),
    /// 错误恢复配置无效。
    #[error("错误恢复配置无效：{0}")]
    Recovery(#[from] RecoverySettingsError),
    /// OpenTelemetry 遥测配置无效。
    #[error("OpenTelemetry 遥测配置无效：{0}")]
    Telemetry(#[from] OtelSettingsError),
    /// OpenTelemetry 导出器初始化失败。
    #[error("OpenTelemetry 导出器初始化失败：{0}")]
    TelemetryInit(String),
    /// 权限模式或规则配置无效。
    #[error("权限配置无效：{0}")]
    Permission(#[from] PermissionSettingsError),
    /// 命令 Hook 配置无效。
    #[error("Hook 配置无效：{0}")]
    Hooks(String),
    /// Prompt 身份或装配模板配置无效。
    #[error("Prompt 配置无效：{0}")]
    Prompt(#[from] crate::harness::prompts::PromptSettingsError),
    /// 提示词输入解析配置无效。
    #[error("提示词输入配置无效：{0}")]
    PromptInput(String),
    /// 用户提问配置无效。
    #[error("用户提问配置无效：{0}")]
    Question(#[from] crate::harness::question::QuestionSettingsError),
    /// 工具发现配置无效。
    #[error("工具发现配置无效：{0}")]
    Tools(String),
    /// 会话目标（Goal）配置无效。
    #[error("会话目标配置无效：{0}")]
    Goal(#[from] crate::harness::goal::GoalSettingsError),
    /// 运行时租约配置无效。
    #[error("运行时租约配置无效：{0}")]
    Lease(String),
    /// 检查点配置无效。
    #[error("检查点配置无效：{0}")]
    Checkpoint(#[from] crate::harness::checkpoint::CheckpointSettingsError),
    /// Inbox 配置无效。
    #[error("Inbox 配置无效：{0}")]
    Inbox(#[from] crate::harness::inbox::InboxSettingsError),
    /// 项目指令加载配置无效。
    #[error("项目指令配置无效：{0}")]
    Instructions(String),
    /// 待办清单配置无效。
    #[error("待办配置无效：{0}")]
    Todo(String),
    /// Worktree 配置无效。
    #[error("Worktree 配置无效：{0}")]
    Worktree(String),
    /// 用户 Shell 配置无效。
    #[error("Shell 配置无效：{0}")]
    Shell(#[from] crate::harness::shell::ShellSettingsError),
    /// 侧问配置无效。
    #[error("侧问配置无效：{0}")]
    SideQuestion(#[from] crate::harness::side_question::SideQuestionSettingsError),
}
