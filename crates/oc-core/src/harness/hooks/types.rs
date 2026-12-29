//! Hook 生命周期事件、类型化负载与决策值对象。

use serde_json::Value;

/// Hook 生命周期事件点。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookEvent {
    /// 用户提交 prompt 前：可阻断提交，或注入附加上下文。
    UserPromptSubmit,
    /// 工具执行前：可阻断执行。
    PreToolUse,
    /// 工具执行后：仅观察，不可回滚副作用。
    PostToolUse,
    /// 本轮即将结束：可观察；完成态可阻断并要求带反馈续跑。
    Stop,
    /// 压缩前：可阻断或注入额外压缩指引。
    PreCompact,
    /// 压缩后：仅观察摘要结果。
    PostCompact,
}

impl HookEvent {
    /// 稳定事件名（日志、遥测与测试用）。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UserPromptSubmit => "UserPromptSubmit",
            Self::PreToolUse => "PreToolUse",
            Self::PostToolUse => "PostToolUse",
            Self::Stop => "Stop",
            Self::PreCompact => "PreCompact",
            Self::PostCompact => "PostCompact",
        }
    }
}

/// Stop 事件对应的 turn 结果。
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
    /// 稳定结果名（遥测与测试用）。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
        }
    }
}

/// 一次 Hook 事件的身份作用域。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookScope {
    session_id: String,
    run_id: String,
    turn_id: String,
    cwd: String,
}

impl HookScope {
    /// 创建 Hook 作用域（会话、run、turn 与工作目录）。
    pub fn new(
        session_id: impl Into<String>,
        run_id: impl Into<String>,
        turn_id: impl Into<String>,
        cwd: impl Into<String>,
    ) -> Self {
        Self {
            session_id: session_id.into(),
            run_id: run_id.into(),
            turn_id: turn_id.into(),
            cwd: cwd.into(),
        }
    }

    /// 使用 `Path` 作为工作目录创建作用域。
    pub fn with_cwd(
        session_id: impl Into<String>,
        run_id: impl Into<String>,
        turn_id: impl Into<String>,
        cwd: &std::path::Path,
    ) -> Self {
        Self::new(
            session_id,
            run_id,
            turn_id,
            cwd.to_string_lossy().into_owned(),
        )
    }

    /// 所属会话标识。
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// 所属 run 标识。
    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    /// 所属 turn 标识。
    pub fn turn_id(&self) -> &str {
        &self.turn_id
    }

    /// 本轮生效的工作目录。
    pub fn cwd(&self) -> &str {
        &self.cwd
    }
}

/// Hook 事件负载：按事件携带最小必要上下文，避免无关字段为空。
#[derive(Debug, Clone, PartialEq)]
pub enum HookPayload {
    /// 工具事件（`PreToolUse`/`PostToolUse`）。
    Tool {
        /// 工具名。
        tool_name: String,
        /// 调用参数。
        arguments: Value,
        /// 工具输出（仅 `PostToolUse` 有值）。
        output: Option<String>,
    },
    /// 用户提交 prompt。
    UserPrompt {
        /// 用户提交的原始 prompt。
        prompt: String,
    },
    /// turn 结束。
    Stop {
        /// turn 结果。
        outcome: StopOutcome,
        /// 最后一次模型文本答复（失败/取消可能为空）。
        last_assistant_message: Option<String>,
        /// 是否已经处于 Stop Hook 触发的反馈续跑中。
        stop_hook_active: bool,
    },
    /// 上下文压缩。
    Compact {
        /// 压缩触发原因。
        reason: String,
        /// 压缩后摘要（仅 `PostCompact` 有值）。
        summary: Option<String>,
    },
}

impl HookPayload {
    /// 工具事件返回工具名，其余事件返回 `None`。
    pub fn tool_name(&self) -> Option<&str> {
        match self {
            Self::Tool { tool_name, .. } => Some(tool_name),
            Self::UserPrompt { .. } | Self::Stop { .. } | Self::Compact { .. } => None,
        }
    }
}

/// 钩子上下文快照（不可变值对象）。
#[derive(Debug, Clone, PartialEq)]
pub struct HookContext {
    event: HookEvent,
    scope: HookScope,
    payload: HookPayload,
}

impl HookContext {
    /// 用户提交 prompt 前上下文。
    pub fn user_prompt(scope: HookScope, prompt: impl Into<String>) -> Self {
        Self {
            event: HookEvent::UserPromptSubmit,
            scope,
            payload: HookPayload::UserPrompt {
                prompt: prompt.into(),
            },
        }
    }

    /// 工具执行前上下文。
    pub fn tool_pre(scope: HookScope, tool_name: impl Into<String>, arguments: Value) -> Self {
        Self {
            event: HookEvent::PreToolUse,
            scope,
            payload: HookPayload::Tool {
                tool_name: tool_name.into(),
                arguments,
                output: None,
            },
        }
    }

    /// 工具执行后上下文。
    pub fn tool_post(
        scope: HookScope,
        tool_name: impl Into<String>,
        arguments: Value,
        output: impl Into<String>,
    ) -> Self {
        Self {
            event: HookEvent::PostToolUse,
            scope,
            payload: HookPayload::Tool {
                tool_name: tool_name.into(),
                arguments,
                output: Some(output.into()),
            },
        }
    }

    /// turn 结束上下文。
    pub fn stop(
        scope: HookScope,
        outcome: StopOutcome,
        last_assistant_message: Option<String>,
        stop_hook_active: bool,
    ) -> Self {
        Self {
            event: HookEvent::Stop,
            scope,
            payload: HookPayload::Stop {
                outcome,
                last_assistant_message,
                stop_hook_active,
            },
        }
    }

    /// 压缩前上下文。
    pub fn compact_pre(scope: HookScope, reason: impl Into<String>) -> Self {
        Self {
            event: HookEvent::PreCompact,
            scope,
            payload: HookPayload::Compact {
                reason: reason.into(),
                summary: None,
            },
        }
    }

    /// 压缩后上下文。
    pub fn compact_post(
        scope: HookScope,
        reason: impl Into<String>,
        summary: impl Into<String>,
    ) -> Self {
        Self {
            event: HookEvent::PostCompact,
            scope,
            payload: HookPayload::Compact {
                reason: reason.into(),
                summary: Some(summary.into()),
            },
        }
    }

    /// 触发事件。
    pub fn event(&self) -> HookEvent {
        self.event
    }

    /// 事件作用域。
    pub fn scope(&self) -> &HookScope {
        &self.scope
    }

    /// 事件负载。
    pub fn payload(&self) -> &HookPayload {
        &self.payload
    }

    /// 工具事件的工具名。
    pub fn tool_name(&self) -> Option<&str> {
        self.payload.tool_name()
    }
}

/// 钩子决策。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookDecision {
    /// 放行。
    Continue,
    /// 阻断（`UserPromptSubmit`/`PreToolUse`/`Stop` 生效），附带原因。
    Block {
        /// 阻断或续跑原因。
        reason: String,
    },
    /// 继续执行并附带额外上下文；`UserPromptSubmit` 注入系统提示词，
    /// `Stop` 作为反馈触发续跑，工具 Hook 忽略该上下文。
    Inject {
        /// 附带上下文文本。
        context: String,
    },
}

impl HookDecision {
    /// 是否未阻断。
    pub fn is_continue(&self) -> bool {
        !matches!(self, Self::Block { .. })
    }
}
