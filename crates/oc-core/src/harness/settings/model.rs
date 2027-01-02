//! `HarnessSettings` 结构、默认值与校验逻辑。

use oc_agent::AgentSettings;
use serde::{Deserialize, Serialize};

use crate::harness::background::BackgroundSettings;
use crate::harness::checkpoint::CheckpointSettings;
use crate::harness::context::InstructionSettings;
use crate::harness::cron::CronSettings;
use crate::harness::execution::{
    DEFAULT_PTY_CAPTURE_BYTES, DEFAULT_TERMINAL_COLS, DEFAULT_TERMINAL_ROWS,
};
use crate::harness::goal::GoalSettings;
use crate::harness::hooks::HooksSettings;
use crate::harness::inbox::InboxSettings;
use crate::harness::lease::LeaseSettings;
use crate::harness::mcp::McpSettings;
use crate::harness::memory::MemorySettings;
use crate::harness::outbox::OutboxSettings;
use crate::harness::policy::PermissionSettings;
use crate::harness::prompt_input::PromptInputSettings;
use crate::harness::prompts::{
    DEFAULT_PROMPT_TEMPLATE, PromptAssembler, PromptSettings, PromptVariables,
    TemplatePromptAssembler, apply_environment, identity_type_for_style, plain_assembly_input,
};
use crate::harness::question::QuestionSettings;
use crate::harness::recovery::RecoverySettings;
use crate::harness::shell::ShellSettings;
use crate::harness::side_question::SideQuestionSettings;
use crate::harness::sidecar::SidecarSettings;
use crate::harness::skills::SkillSettings;
use crate::harness::subagent::SubagentSettings;
use crate::harness::team::TeamSettings;
use crate::harness::telemetry::OtelSettings;
use crate::harness::terminal::TerminalShell;
use crate::harness::todo::TodoSettings;
use crate::harness::tools::ToolSearchSettings;
use crate::harness::web::WebSearchSettings;
use crate::harness::worktree::WorktreeSettings;

use super::constants::{
    DEFAULT_COMMAND_TIMEOUT_MS, DEFAULT_CONTEXT_WINDOW_TOKENS, DEFAULT_KEEP_RECENT_TOKENS,
    DEFAULT_MAX_COMPACTION_INPUT_CHARS, DEFAULT_MAX_FILE_READ_BYTES, DEFAULT_MAX_LIST_ENTRIES,
    DEFAULT_MAX_PARALLEL_TOOL_CALLS, DEFAULT_MAX_TOOL_OUTPUT_CHARS, DEFAULT_MODEL_ID,
    DEFAULT_RESERVE_TOKENS, DEFAULT_STOP_HOOK_BLOCK_CAP, DEFAULT_TOOL_RESULT_KEEP_RECENT,
    DEFAULT_TOOL_RESULT_PRUNE_CHARS, DEFAULT_WEB_FETCH_MAX_BYTES, DEFAULT_WEB_FETCH_MAX_CHARS,
    DEFAULT_WEB_FETCH_MAX_REDIRECTS, DEFAULT_WEB_FETCH_TIMEOUT_MS, DEFAULT_WEB_FETCH_USER_AGENT,
    MAX_PARALLEL_TOOL_CALLS, MAX_STOP_HOOK_BLOCK_CAP,
};
use super::error::HarnessSettingsError;

/// Harness 运行时设置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessSettings {
    /// 请求 Provider 时使用的默认模型标识。
    pub default_model: String,
    /// 系统提示词模板标识（code/design/work/general）。
    pub prompt_template: String,
    /// 用户身份与偏好提示词，追加在模板正文之后。
    pub identity_prompt: String,
    /// 直接覆盖渲染结果的提示词（Agent 定义用）；为空表示按模板渲染。
    pub prompt_override: Option<String>,
    /// Agent 状态机与未来 Agent Profile 共享的预算设置。
    pub agent: AgentSettings,
    /// 单条命令超时时间，单位为毫秒。
    pub command_timeout_ms: u64,
    /// PTY 命令默认终端列数。
    pub command_pty_cols: u16,
    /// PTY 命令默认终端行数。
    pub command_pty_rows: u16,
    /// PTY 输出内存捕获上限（字节）。
    pub command_pty_max_capture_bytes: usize,
    /// 终端命令默认 shell。
    pub command_shell: TerminalShell,
    /// 终端 shell 可执行文件路径覆盖；为空时自动解析。
    pub command_shell_path: Option<String>,
    /// 单次读取文件的最大字节数。
    pub max_file_read_bytes: usize,
    /// 工具结果进入上下文前的最大字符数。
    pub max_tool_output_chars: usize,
    /// 单次目录列举的最大条目数。
    pub max_list_entries: usize,
    /// 是否在模型上下文接近阈值时自动触发压缩。
    pub auto_compact: bool,
    /// 是否在模型请求期间后台异步执行自动压缩；关闭时回落同步压缩。
    pub background_compaction: bool,
    /// 模型上下文窗口估算上限。
    pub context_window_tokens: u64,
    /// 为模型输出预留的 token 预算。
    pub reserve_tokens: u64,
    /// 压缩时保留最近消息的 token 预算。
    pub keep_recent_tokens: u64,
    /// 生成压缩摘要时传给模型的最大字符数。
    pub max_compaction_input_chars: usize,
    /// 压缩摘要专用模型；`None` 表示复用当前 turn 模型。
    pub compaction_model: Option<String>,
    /// 投影到模型前保留的最近工具结果条数（不裁剪）。
    pub tool_result_keep_recent: usize,
    /// 较早工具结果超过该字符数时裁剪为占位说明；0 表示关闭裁剪。
    pub tool_result_prune_chars: usize,
    /// 是否启用 Prompt Cache 前缀策略与缓存 usage 统计。
    pub prompt_cache_enabled: bool,
    /// 是否在模型请求前调用 Provider 精确 token 计数。
    pub exact_token_counting: bool,
    /// 推理强度覆盖；None 表示由 Provider 使用模型默认值。
    pub reasoning_effort: Option<String>,
    /// 是否允许相邻只读工具调用并发执行。
    pub parallel_tool_calls: bool,
    /// 单批工具调用并发上限（1..=16）。
    pub max_parallel_tool_calls: usize,
    /// Stop Hook 连续阻断续跑上限（1..=100）。
    pub stop_hook_block_cap: usize,
    /// 后台任务输出环与并发上限。
    pub background: BackgroundSettings,
    /// 子代理开关、嵌套深度、并发、模型调用预算与等待上限。
    pub subagent: SubagentSettings,
    /// Cron 定时任务开关、上限、并发、TTL、轮询与补跑策略。
    pub cron: CronSettings,
    /// Sidecar 握手/请求超时、自动重启次数与退避。
    pub sidecar: SidecarSettings,
    /// Agent Teams 开关、成员上限、单轮模型预算与消息长度上限。
    pub team: TeamSettings,
    /// 任务级 Git worktree 管理开关。
    pub worktree: WorktreeSettings,
    /// MCP 客户端目录刷新、分页与资源读取设置。
    pub mcp: McpSettings,
    /// Outbox 投递 worker 设置。
    pub outbox: OutboxSettings,
    /// 错误恢复策略设置。
    pub recovery: RecoverySettings,
    /// OpenTelemetry 遥测导出设置（默认关闭）。
    pub telemetry: OtelSettings,
    /// Skill 技能开关与注入预算。
    pub skills: SkillSettings,
    /// 长期记忆开关、召回预算与写入约束。
    pub memory: MemorySettings,
    /// 网页抓取总超时时间（毫秒）。
    pub web_fetch_timeout_ms: u64,
    /// 网页抓取响应体最大字节数。
    pub web_fetch_max_bytes: usize,
    /// 网页抓取输出最大字符数。
    pub web_fetch_max_chars: usize,
    /// 网页抓取最大重定向次数。
    pub web_fetch_max_redirects: u32,
    /// 网页抓取 User-Agent。
    pub web_fetch_user_agent: String,
    /// Web 搜索 provider 选择、预算与每 provider 端点/凭据配置。
    pub web_search: WebSearchSettings,
    /// 权限模式与声明式规则。
    pub permission: PermissionSettings,
    /// 配置化命令 Hook。
    pub hooks: HooksSettings,
    /// 五模式身份提示词与装配模板。
    pub prompts: PromptSettings,
    /// 多模态提示词输入解析开关与预算。
    pub prompt_input: PromptInputSettings,
    /// 用户提问工具开关与等待超时。
    pub question: QuestionSettings,
    /// 工具发现、延迟加载与激活配置。
    pub tool_search: ToolSearchSettings,
    /// 会话目标（Goal）开关、预算与阈值。
    pub goal: GoalSettings,
    /// 多进程 worker 租约 TTL 与续约间隔。
    pub lease: LeaseSettings,
    /// 会话检查点与工作区快照设置。
    pub checkpoint: CheckpointSettings,
    /// 持久化消息队列与引导设置。
    pub inbox: InboxSettings,
    /// 项目/用户指令加载限制。
    pub instructions: InstructionSettings,
    /// 会话待办清单限制。
    pub todo: TodoSettings,
    /// 用户显式 Shell 模式配置。
    pub shell: ShellSettings,
    /// `/btw` 一次性侧问配置。
    pub side_question: SideQuestionSettings,
}

impl Default for HarnessSettings {
    fn default() -> Self {
        Self {
            default_model: DEFAULT_MODEL_ID.to_owned(),
            prompt_template: DEFAULT_PROMPT_TEMPLATE.to_owned(),
            identity_prompt: String::new(),
            prompt_override: None,
            agent: AgentSettings::default(),
            command_timeout_ms: DEFAULT_COMMAND_TIMEOUT_MS,
            command_pty_cols: DEFAULT_TERMINAL_COLS,
            command_pty_rows: DEFAULT_TERMINAL_ROWS,
            command_pty_max_capture_bytes: DEFAULT_PTY_CAPTURE_BYTES,
            command_shell: TerminalShell::Default,
            command_shell_path: None,
            max_file_read_bytes: DEFAULT_MAX_FILE_READ_BYTES,
            max_tool_output_chars: DEFAULT_MAX_TOOL_OUTPUT_CHARS,
            max_list_entries: DEFAULT_MAX_LIST_ENTRIES,
            auto_compact: true,
            background_compaction: true,
            context_window_tokens: DEFAULT_CONTEXT_WINDOW_TOKENS,
            reserve_tokens: DEFAULT_RESERVE_TOKENS,
            keep_recent_tokens: DEFAULT_KEEP_RECENT_TOKENS,
            max_compaction_input_chars: DEFAULT_MAX_COMPACTION_INPUT_CHARS,
            compaction_model: None,
            tool_result_keep_recent: DEFAULT_TOOL_RESULT_KEEP_RECENT,
            tool_result_prune_chars: DEFAULT_TOOL_RESULT_PRUNE_CHARS,
            prompt_cache_enabled: true,
            exact_token_counting: false,
            reasoning_effort: None,
            parallel_tool_calls: true,
            max_parallel_tool_calls: DEFAULT_MAX_PARALLEL_TOOL_CALLS,
            stop_hook_block_cap: DEFAULT_STOP_HOOK_BLOCK_CAP,
            background: BackgroundSettings::default(),
            subagent: SubagentSettings::default(),
            cron: CronSettings::default(),
            sidecar: SidecarSettings::default(),
            team: TeamSettings::default(),
            worktree: WorktreeSettings::default(),
            mcp: McpSettings::default(),
            outbox: OutboxSettings::default(),
            recovery: RecoverySettings::default(),
            telemetry: OtelSettings::default(),
            skills: SkillSettings::default(),
            memory: MemorySettings::default(),
            web_fetch_timeout_ms: DEFAULT_WEB_FETCH_TIMEOUT_MS,
            web_fetch_max_bytes: DEFAULT_WEB_FETCH_MAX_BYTES,
            web_fetch_max_chars: DEFAULT_WEB_FETCH_MAX_CHARS,
            web_fetch_max_redirects: DEFAULT_WEB_FETCH_MAX_REDIRECTS,
            web_fetch_user_agent: DEFAULT_WEB_FETCH_USER_AGENT.to_owned(),
            web_search: WebSearchSettings::default(),
            permission: PermissionSettings::default(),
            hooks: HooksSettings::default(),
            prompts: PromptSettings::default(),
            prompt_input: PromptInputSettings::default(),
            question: QuestionSettings::default(),
            tool_search: ToolSearchSettings::default(),
            goal: GoalSettings::default(),
            lease: LeaseSettings::default(),
            checkpoint: CheckpointSettings::default(),
            inbox: InboxSettings::default(),
            instructions: InstructionSettings::default(),
            todo: TodoSettings::default(),
            shell: ShellSettings::default(),
            side_question: SideQuestionSettings::default(),
        }
    }
}

impl HarnessSettings {
    /// 校验配置范围与组合约束。
    pub fn validate(&self) -> Result<(), HarnessSettingsError> {
        self.validate_core()?;
        self.validate_runtime_sections()?;
        self.validate_interaction_sections()
    }

    fn validate_core(&self) -> Result<(), HarnessSettingsError> {
        if self.default_model.trim().is_empty() {
            return Err(HarnessSettingsError::EmptyDefaultModel);
        }
        if self.prompt_template.trim().is_empty() {
            return Err(HarnessSettingsError::EmptyPromptTemplate);
        }
        self.agent.validate()?;
        self.validate_command_settings()?;
        self.validate_output_limits()?;
        self.validate_web_settings()?;
        self.memory
            .validate()
            .map_err(HarnessSettingsError::Memory)?;
        if self.max_parallel_tool_calls == 0
            || self.max_parallel_tool_calls > MAX_PARALLEL_TOOL_CALLS
        {
            return Err(HarnessSettingsError::InvalidParallelToolCalls);
        }
        if self.stop_hook_block_cap == 0 || self.stop_hook_block_cap > MAX_STOP_HOOK_BLOCK_CAP {
            return Err(HarnessSettingsError::InvalidStopHookBlockCap);
        }
        Ok(())
    }

    fn validate_runtime_sections(&self) -> Result<(), HarnessSettingsError> {
        self.skills
            .validate()
            .map_err(HarnessSettingsError::Skills)?;
        self.background
            .validate()
            .map_err(HarnessSettingsError::Background)?;
        self.subagent
            .validate()
            .map_err(HarnessSettingsError::Subagent)?;
        self.cron.validate().map_err(HarnessSettingsError::Cron)?;
        self.sidecar
            .validate()
            .map_err(HarnessSettingsError::Sidecar)?;
        self.team.validate().map_err(HarnessSettingsError::Team)?;
        self.mcp.validate().map_err(HarnessSettingsError::Mcp)?;
        self.outbox
            .validate()
            .map_err(HarnessSettingsError::Outbox)?;
        self.recovery
            .validate()
            .map_err(HarnessSettingsError::Recovery)?;
        self.telemetry.validate()?;
        self.permission
            .validate()
            .map_err(HarnessSettingsError::Permission)?;
        self.hooks.validate().map_err(HarnessSettingsError::Hooks)?;
        Ok(())
    }

    fn validate_interaction_sections(&self) -> Result<(), HarnessSettingsError> {
        self.prompts
            .validate()
            .map_err(HarnessSettingsError::Prompt)?;
        self.prompt_input
            .validate()
            .map_err(HarnessSettingsError::PromptInput)?;
        self.question
            .validate()
            .map_err(HarnessSettingsError::Question)?;
        self.tool_search
            .validate()
            .map_err(HarnessSettingsError::Tools)?;
        self.goal.validate().map_err(HarnessSettingsError::Goal)?;
        self.lease.validate().map_err(HarnessSettingsError::Lease)?;
        self.checkpoint
            .validate()
            .map_err(HarnessSettingsError::Checkpoint)?;
        self.inbox.validate().map_err(HarnessSettingsError::Inbox)?;
        self.instructions
            .validate()
            .map_err(HarnessSettingsError::Instructions)?;
        self.todo.validate().map_err(HarnessSettingsError::Todo)?;
        self.shell.validate().map_err(HarnessSettingsError::Shell)?;
        self.side_question
            .validate()
            .map_err(HarnessSettingsError::SideQuestion)?;
        self.worktree
            .validate()
            .map_err(HarnessSettingsError::Worktree)?;
        Ok(())
    }

    /// 返回扣除输出预留后的可用上下文 token 预算。
    pub fn effective_context_limit(&self) -> u64 {
        self.context_window_tokens
            .saturating_sub(self.reserve_tokens)
    }

    /// 渲染无运行上下文的系统提示词：显式覆盖优先，否则按模板推断模式并装配。
    pub fn render_system_prompt(&self, workspace: &str) -> String {
        let identity_type = identity_type_for_style(&self.prompt_template);
        self.render_system_prompt_for_mode(identity_type.id(), workspace)
    }

    /// 按指定模式渲染无工具/Skill 上下文的系统提示词（用于团队/压缩等辅助场景）。
    pub fn render_system_prompt_for_mode(&self, mode: &str, workspace: &str) -> String {
        if let Some(prompt) = &self.prompt_override {
            return prompt.clone();
        }
        let mut input = plain_assembly_input(
            "settings-preview",
            mode,
            self.prompts.identity(mode),
            &self.prompt_template,
            self.prompts.assembly_template(mode),
            &self.identity_prompt,
            workspace,
        );
        let environment = crate::harness::context::EnvironmentContext {
            workspace: workspace.to_owned(),
            platform: PromptVariables::detect_platform().to_owned(),
            shell: self
                .command_shell_path
                .clone()
                .unwrap_or_else(|| self.command_shell.as_str().to_owned()),
            date_utc: PromptVariables::today_utc(),
            git_branch: None,
            git_dirty: None,
        };
        apply_environment(&mut input, &environment);
        TemplatePromptAssembler::new()
            .assemble(&input)
            .system_prompt
    }
}
