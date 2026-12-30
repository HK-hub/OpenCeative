//! Hook 事件目录：覆盖会话、环境、提示词/上下文、模型、工具、权限、压缩、
//! turn 终止与子代理生命周期。

/// Hook 生命周期事件点。
///
/// 命名对齐 Claude Code / Codex / OpenClaw 的事件语义；所有事件均按
/// `Blocking` 或 `Background` 监听器执行，事件本身不决定监听器执行模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HookEvent {
    /// 会话首次启动或恢复；可在首次模型步前阻断或注入会话上下文。
    SessionStart,
    /// 会话初始化完成（首个用户消息与 TurnStarted 已持久化，即将进入模型步）。
    SessionReady,
    /// 会话结束（服务关闭等生命周期终点）。
    SessionEnd,
    /// 当前 turn 的执行环境快照已解析（平台/shell/工作区/Git 分支与脏状态）。
    EnvironmentResolved,
    /// 本 turn 生效工作目录与会话工作目录不同（例如 worktree 覆盖）。
    CwdChanged,
    /// 用户提交消息前；可阻断提交或注入附加上下文。
    UserPromptSubmit,
    /// turn 开始（用户输入与 turn 启动记录已持久化，尚未进入首个模型步）。
    TurnStart,
    /// 系统提示词装配前；可注入本次装配的附加上下文。
    PromptAssemble,
    /// 系统提示词装配完成后；可观察最终长度与工具/上下文规模。
    PromptAssembled,
    /// 本模型步上下文投影与预算（含必要压缩）就绪。
    ContextReady,
    /// 本模型步模型与 Provider 已解析（含选择来源）。
    ModelResolved,
    /// 即将发起模型请求（请求快照已构建）。
    PreModelRequest,
    /// 模型请求成功返回（含 usage、finish reason、工具调用数与延迟）。
    PostModelRequest,
    /// 模型请求失败（可记录告警或注入下一轮恢复上下文）。
    ModelRequestFailed,
    /// 工具执行前（参数已通过 schema 校验、策略评估前）；可阻断、改写参数或显式允许。
    PreToolUse,
    /// 工具成功执行后；可观察、改写输出或追加反馈。
    PostToolUse,
    /// 工具执行失败（工具级错误或执行环境错误）后。
    PostToolUseFailure,
    /// 一批模型工具调用全部完成、即将进入下一模型请求前触发一次。
    PostToolBatch,
    /// 策略要求人工审批时、弹出审批前；可允许、阻断或观察。
    PermissionRequest,
    /// 上下文压缩前；可阻断或注入压缩指引。
    PreCompact,
    /// 上下文压缩完成后；可观察摘要与用量。
    PostCompact,
    /// 模型正常完成答复、turn 即将收尾前（可阻断并要求带反馈续跑）。
    Stop,
    /// turn 因 provider/执行错误结束；仅观察。
    StopFailure,
    /// 用户或调度器取消 turn；仅观察。
    Interrupt,
    /// 子代理即将启动；可阻断或注入初始化上下文。
    SubagentStart,
    /// 子代理结束；仅观察结果或注入摘要。
    SubagentStop,
}

impl HookEvent {
    /// 全部事件（用于文档、审计与测试遍历）。
    pub const ALL: [Self; 26] = [
        Self::SessionStart,
        Self::SessionReady,
        Self::SessionEnd,
        Self::EnvironmentResolved,
        Self::CwdChanged,
        Self::UserPromptSubmit,
        Self::TurnStart,
        Self::PromptAssemble,
        Self::PromptAssembled,
        Self::ContextReady,
        Self::ModelResolved,
        Self::PreModelRequest,
        Self::PostModelRequest,
        Self::ModelRequestFailed,
        Self::PreToolUse,
        Self::PostToolUse,
        Self::PostToolUseFailure,
        Self::PostToolBatch,
        Self::PermissionRequest,
        Self::PreCompact,
        Self::PostCompact,
        Self::Stop,
        Self::StopFailure,
        Self::Interrupt,
        Self::SubagentStart,
        Self::SubagentStop,
    ];

    /// 解析事件名：接受规范 PascalCase、snake_case 与大小写折叠形式。
    pub fn parse(raw: &str) -> Option<Self> {
        let key = fold(raw);
        Self::ALL
            .into_iter()
            .find(|event| fold(event.as_str()) == key)
    }

    /// 稳定事件名（日志、遥测、命令 Hook JSON 与配置）。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SessionStart => "SessionStart",
            Self::SessionReady => "SessionReady",
            Self::SessionEnd => "SessionEnd",
            Self::EnvironmentResolved => "EnvironmentResolved",
            Self::CwdChanged => "CwdChanged",
            Self::UserPromptSubmit => "UserPromptSubmit",
            Self::TurnStart => "TurnStart",
            Self::PromptAssemble => "PromptAssemble",
            Self::PromptAssembled => "PromptAssembled",
            Self::ContextReady => "ContextReady",
            Self::ModelResolved => "ModelResolved",
            Self::PreModelRequest => "PreModelRequest",
            Self::PostModelRequest => "PostModelRequest",
            Self::ModelRequestFailed => "ModelRequestFailed",
            Self::PreToolUse => "PreToolUse",
            Self::PostToolUse => "PostToolUse",
            Self::PostToolUseFailure => "PostToolUseFailure",
            Self::PostToolBatch => "PostToolBatch",
            Self::PermissionRequest => "PermissionRequest",
            Self::PreCompact => "PreCompact",
            Self::PostCompact => "PostCompact",
            Self::Stop => "Stop",
            Self::StopFailure => "StopFailure",
            Self::Interrupt => "Interrupt",
            Self::SubagentStart => "SubagentStart",
            Self::SubagentStop => "SubagentStop",
        }
    }

    /// 事件是否属于工具/权限类（matcher 通常匹配工具名）。
    pub const fn is_tool_scoped(self) -> bool {
        matches!(
            self,
            Self::PreToolUse
                | Self::PostToolUse
                | Self::PostToolUseFailure
                | Self::PermissionRequest
        )
    }

    /// 事件是否代表 turn 的终止点。
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Stop | Self::StopFailure | Self::Interrupt)
    }
}

fn fold(raw: &str) -> String {
    raw.chars()
        .filter(|ch| !matches!(ch, '_' | '-' | '.' | ' '))
        .flat_map(char::to_lowercase)
        .collect()
}
