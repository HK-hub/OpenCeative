//! Hook 负载结构：按事件域拆分的最小必要上下文。

use serde_json::Value;

/// 会话生命周期负载（`SessionStart`/`SessionReady`/`SessionEnd`）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SessionPayload {
    /// 启动来源（`startup`/`resume` 等）。
    pub source: Option<String>,
    /// 结束原因（`shutdown` 等）。
    pub reason: Option<String>,
    /// 会话默认/生效模型。
    pub model: Option<String>,
    /// 系统提示词模板标识。
    pub template: Option<String>,
    /// 当前平台标识（OS/架构）。
    pub platform: Option<String>,
    /// 当前终端 shell 标识。
    pub shell: Option<String>,
    /// 检测到的 Git 分支或短提交。
    pub git_branch: Option<String>,
    /// Git 工作区是否存在未提交变更。
    pub git_dirty: Option<bool>,
    /// 当前已注册工具数量。
    pub tool_count: Option<usize>,
}

impl SessionPayload {
    /// 会话启动负载。
    pub fn start(source: impl Into<String>) -> Self {
        Self {
            source: Some(source.into()),
            ..Self::default()
        }
    }

    /// 会话结束负载。
    pub fn end(reason: impl Into<String>) -> Self {
        Self {
            reason: Some(reason.into()),
            ..Self::default()
        }
    }

    /// 会话就绪负载。
    pub fn ready(model: impl Into<String>, template: impl Into<String>, tool_count: usize) -> Self {
        Self {
            model: Some(model.into()),
            template: Some(template.into()),
            tool_count: Some(tool_count),
            ..Self::default()
        }
    }
}

/// 环境快照负载（`EnvironmentResolved`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvironmentPayload {
    /// 工作区路径。
    pub workspace: String,
    /// 运行平台标识。
    pub platform: String,
    /// 终端 shell 标识。
    pub shell: String,
    /// 当前 UTC 日期（`YYYY-MM-DD`）。
    pub date_utc: String,
    /// 检测到的 Git 分支或短提交。
    pub git_branch: Option<String>,
    /// Git 工作区脏状态。
    pub git_dirty: Option<bool>,
}

/// 工作目录变化负载（`CwdChanged`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CwdPayload {
    /// 变化前的会话工作目录。
    pub previous_cwd: String,
    /// 变化原因（如 `turn_cwd_override`）。
    pub reason: String,
}

/// turn 启动负载（`TurnStart`）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TurnPayload {
    /// 本 turn 生效模型。
    pub model: Option<String>,
    /// 是否由 Inbox 调度器启动。
    pub from_inbox: bool,
    /// 是否为顶层会话 turn（非子代理）。
    pub top_level: bool,
}

/// 逻辑 Step 生命周期负载（`PreStep`/`StepStarted`/`StepEnded`）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StepPayload {
    /// 逻辑 Step 编号（从 1 开始）。
    pub step: u32,
    /// 当前生效模型标识。
    pub model: String,
    /// Step 状态（仅 `StepEnded` 等阶段填写，例如 `started/completed/failed/cancelled`）。
    pub status: Option<String>,
    /// Step 结果类别（`text/tools/failed/cancelled` 等）。
    pub outcome: Option<String>,
}

impl StepPayload {
    /// 以 Step 编号与模型创建负载。
    pub fn new(step: u32, model: impl Into<String>) -> Self {
        Self {
            step,
            model: model.into(),
            status: None,
            outcome: None,
        }
    }
}

/// 用户提交负载（`UserPromptSubmit`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserPromptPayload {
    /// 用户原始文本。
    pub prompt: String,
    /// 附件数量。
    pub attachment_count: usize,
}

/// 提示词装配负载（`PromptAssemble`/`PromptAssembled`）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PromptPayload {
    /// 风格模板标识。
    pub template: String,
    /// 会话模式。
    pub mode: String,
    /// 生效身份提示词（或覆盖提示词摘要）。
    pub identity: String,
    /// 工作区路径。
    pub workspace: String,
    /// 装配后的提示词字符数（装配前为 0）。
    pub prompt_chars: usize,
    /// 装配时注入的 Hook 上下文条数。
    pub injected_context_count: usize,
    /// 可见工具数量。
    pub tool_count: usize,
}

/// 模型生命周期负载（`ModelResolved`/`PreModelRequest`/`PostModelRequest`/`RequestFinish`/`ModelRequestFailed`）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModelPayload {
    /// 本模型步解析后的模型标识。
    pub model: String,
    /// Provider 标识。
    pub provider: Option<String>,
    /// Provider 协议标识。
    pub protocol: Option<String>,
    /// 调用方请求的模型标识（如默认模型）。
    pub requested_model: Option<String>,
    /// 模型选择来源（`request`/`profile`/`inherited_parent`）。
    pub selection_source: Option<String>,
    /// 投影后的消息数量。
    pub message_count: Option<usize>,
    /// 模型可见工具数量。
    pub tool_count: Option<usize>,
    /// 预估输入 token 数。
    pub estimated_tokens: Option<u64>,
    /// Provider 返回的 finish reason。
    pub finish_reason: Option<String>,
    /// 输入 token 用量。
    pub input_tokens: Option<u64>,
    /// 输出 token 用量。
    pub output_tokens: Option<u64>,
    /// 返回的工具调用数量。
    pub tool_call_count: Option<usize>,
    /// 本次模型请求耗时（毫秒）。
    pub latency_ms: Option<u64>,
    /// 失败错误码（仅失败事件）。
    pub error_code: Option<String>,
    /// 模型响应文本字符数（`PostModelRequest`/`RequestFinish`）。
    pub content_chars: Option<usize>,
}

impl ModelPayload {
    /// 以模型标识创建负载。
    pub fn new(model: impl Into<String>) -> Self {
        Self {
            model: model.into(),
            ..Self::default()
        }
    }
}

/// 上下文就绪负载（`ContextReady`）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ContextPayload {
    /// 投影后的消息数量。
    pub message_count: usize,
    /// 可见工具数量。
    pub tool_count: usize,
    /// 延迟加载（未暴露 schema）的工具数量。
    pub deferred_tool_count: usize,
    /// 预估输入 token 数。
    pub estimated_tokens: u64,
    /// 本步是否执行了压缩。
    pub compaction_applied: bool,
    /// 召回的记忆条数。
    pub memory_count: usize,
    /// 注入的技能条数。
    pub skill_count: usize,
}

/// 工具事件负载（`PreToolUse`/`PostToolUse`/`PostToolUseFailure`）。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ToolPayload {
    /// 工具名称。
    pub tool_name: String,
    /// 工具参数（JSON）。
    pub tool_input: Value,
    /// 模型侧工具调用标识。
    pub tool_use_id: Option<String>,
    /// 本步工具调用序号。
    pub call_index: Option<u32>,
    /// 工具输出（仅 `PostToolUse`）。
    pub tool_output: Option<String>,
    /// 错误文本（仅 `PostToolUseFailure`）。
    pub error: Option<String>,
    /// 执行耗时（毫秒）。
    pub duration_ms: Option<u64>,
}

impl ToolPayload {
    /// 创建包含工具名与参数的负载。
    pub fn new(tool_name: impl Into<String>, tool_input: Value) -> Self {
        Self {
            tool_name: tool_name.into(),
            tool_input,
            ..Self::default()
        }
    }

    /// 注入调用标识与序号。
    pub fn with_call(mut self, tool_use_id: Option<String>, call_index: Option<u32>) -> Self {
        self.tool_use_id = tool_use_id;
        self.call_index = call_index;
        self
    }

    /// 注入成功输出与耗时。
    pub fn with_output(mut self, output: impl Into<String>, duration_ms: Option<u64>) -> Self {
        self.tool_output = Some(output.into());
        self.duration_ms = duration_ms;
        self
    }

    /// 注入失败错误与耗时。
    pub fn with_error(mut self, error: impl Into<String>, duration_ms: Option<u64>) -> Self {
        self.error = Some(error.into());
        self.duration_ms = duration_ms;
        self
    }
}

/// 工具批次中的单条调用摘要。
#[derive(Debug, Clone, PartialEq)]
pub struct ToolBatchItemPayload {
    /// 工具名称。
    pub tool_name: String,
    /// 工具参数（JSON）。
    pub tool_input: Value,
    /// 模型侧工具调用标识。
    pub tool_use_id: String,
    /// 是否失败。
    pub is_error: bool,
    /// 工具输出（错误时为错误文本）。
    pub tool_output: Option<String>,
}

/// 工具批次完成负载（`PostToolBatch`）。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ToolBatchPayload {
    /// 本批全部工具调用。
    pub tool_calls: Vec<ToolBatchItemPayload>,
}

/// 审批请求负载（`PermissionRequest`）。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PermissionPayload {
    /// 工具名称。
    pub tool_name: String,
    /// 工具参数（JSON 序列化文本）。
    pub tool_input: Value,
    /// 模型侧工具调用标识。
    pub tool_use_id: Option<String>,
    /// 风险等级标签。
    pub risk: String,
    /// 审批摘要。
    pub summary: String,
    /// 审批决定（仅结果事件）。
    pub decision: Option<String>,
    /// 拒绝/阻断原因（仅 `PermissionDenied`）。
    pub reason: Option<String>,
}

/// 上下文压缩负载（`PreCompact`/`PostCompact`）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CompactPayload {
    /// 触发原因（`manual`/`auto`/`overflow` 等）。
    pub trigger: String,
    /// 压缩前 token 估算。
    pub tokens_before: Option<u64>,
    /// 压缩摘要（仅 `PostCompact`）。
    pub summary: Option<String>,
    /// 摘要模型输入 token 用量。
    pub input_tokens: Option<u64>,
    /// 摘要模型输出 token 用量。
    pub output_tokens: Option<u64>,
}

impl CompactPayload {
    /// 以触发原因创建压缩负载。
    pub fn new(trigger: impl Into<String>) -> Self {
        Self {
            trigger: trigger.into(),
            ..Self::default()
        }
    }
}

/// turn 终止结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopOutcome {
    /// 模型正常结束（无工具调用）。
    Completed,
    /// 用户或调度器取消。
    Cancelled,
    /// turn 以错误结束。
    Failed,
}

impl StopOutcome {
    /// 稳定结果名（遥测、JSON 与测试用）。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
        }
    }
}

/// turn 终止负载（`Stop`/`StopFailure`/`Interrupt`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StopPayload {
    /// turn 结果。
    pub outcome: StopOutcome,
    /// 最后一次模型文本答复。
    pub last_assistant_message: Option<String>,
    /// 是否已处于 Stop Hook 触发的反馈续跑中。
    pub stop_hook_active: bool,
    /// 失败错误码（仅 `StopFailure`）。
    pub error_code: Option<String>,
}

/// 子代理生命周期负载（`SubagentStart`/`SubagentStop`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentPayload {
    /// 子代理会话标识。
    pub child_session_id: String,
    /// 子代理画像标识。
    pub profile: Option<String>,
    /// 子代理生效模型。
    pub model: Option<String>,
    /// 父代理当前模型。
    pub parent_model: Option<String>,
    /// 结束结果（仅 `SubagentStop`）。
    pub outcome: Option<String>,
}
