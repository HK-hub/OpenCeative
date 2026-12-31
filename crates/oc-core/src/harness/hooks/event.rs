//! Hook 事件目录：覆盖会话、指令、环境、配置、提示词/上下文、模型、工具、权限、
//! 文件、压缩、任务、worktree、通知、turn 终止与子代理生命周期。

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
    /// 项目/用户指令文件进入模型上下文（每文件一次，turn 内去重）。
    InstructionsLoaded,
    /// 当前 turn 的执行环境快照已解析（平台/shell/工作区/Git 分支与脏状态）。
    EnvironmentResolved,
    /// 本 turn 生效工作目录与会话工作目录不同（例如 worktree 覆盖）。
    CwdChanged,
    /// 配置热重载成功发布后（观察事件，不承诺回滚）。
    ConfigChange,
    /// 用户提交消息前；可阻断提交或注入附加上下文。
    UserPromptSubmit,
    /// turn 开始（用户输入与 turn 启动记录已持久化，尚未进入首个模型步）。
    TurnStart,
    /// 逻辑 Step 开始、上下文装配之前；可阻断该步或注入附加上下文。
    PreStep,
    /// 逻辑 Step 已开始（持久 StepStarted 写入后，观察事件）。
    StepStarted,
    /// 逻辑 Step 已结束（持久 StepEnded 写入后，观察事件）。
    StepEnded,
    /// 系统提示词装配前；可注入本次装配的附加上下文。
    PromptAssemble,
    /// 系统提示词装配完成后；可观察最终长度与工具/上下文规模。
    PromptAssembled,
    /// 本模型步上下文投影与预算（含必要压缩）就绪。
    ContextReady,
    /// 本模型步模型与 Provider 已解析（含选择来源）。
    ModelResolved,
    /// 自动 fallback 切换模型前；可阻断切换。
    PreModelSwitch,
    /// 模型切换成功后（观察事件）。
    PostModelSwitch,
    /// 即将发起模型请求（请求快照已构建）。
    PreModelRequest,
    /// 模型请求成功返回（含 usage、finish reason、工具调用数与延迟）。
    PostModelRequest,
    /// 模型请求尝试结束并即将结算响应；可要求重试、改写输出或阻断。
    RequestFinish,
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
    /// 策略拒绝、审批拒绝/过期或审批 Hook 阻断时（观察事件）。
    PermissionDenied,
    /// 内置文件工具成功修改文件后（工具驱动，不是文件系统 watcher）。
    FileChanged,
    /// 上下文压缩前；可阻断或注入压缩指引。
    PreCompact,
    /// 上下文压缩完成后；可观察摘要与用量。
    PostCompact,
    /// 任务创建前；可阻断创建。
    TaskCreated,
    /// 任务标记完成前；可阻断完成。
    TaskCompleted,
    /// worktree 创建前；可阻断创建。
    WorktreeCreate,
    /// worktree 删除前；可阻断删除。
    WorktreeRemove,
    /// 后台任务/子代理/团队/Cron 通知注入前（观察事件）。
    Notification,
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
    pub const ALL: [Self; 41] = [
        Self::SessionStart,
        Self::SessionReady,
        Self::SessionEnd,
        Self::InstructionsLoaded,
        Self::EnvironmentResolved,
        Self::CwdChanged,
        Self::ConfigChange,
        Self::UserPromptSubmit,
        Self::TurnStart,
        Self::PreStep,
        Self::StepStarted,
        Self::StepEnded,
        Self::PromptAssemble,
        Self::PromptAssembled,
        Self::ContextReady,
        Self::ModelResolved,
        Self::PreModelSwitch,
        Self::PostModelSwitch,
        Self::PreModelRequest,
        Self::PostModelRequest,
        Self::RequestFinish,
        Self::ModelRequestFailed,
        Self::PreToolUse,
        Self::PostToolUse,
        Self::PostToolUseFailure,
        Self::PostToolBatch,
        Self::PermissionRequest,
        Self::PermissionDenied,
        Self::FileChanged,
        Self::PreCompact,
        Self::PostCompact,
        Self::TaskCreated,
        Self::TaskCompleted,
        Self::WorktreeCreate,
        Self::WorktreeRemove,
        Self::Notification,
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
            Self::InstructionsLoaded => "InstructionsLoaded",
            Self::EnvironmentResolved => "EnvironmentResolved",
            Self::CwdChanged => "CwdChanged",
            Self::ConfigChange => "ConfigChange",
            Self::UserPromptSubmit => "UserPromptSubmit",
            Self::TurnStart => "TurnStart",
            Self::PreStep => "PreStep",
            Self::StepStarted => "StepStarted",
            Self::StepEnded => "StepEnded",
            Self::PromptAssemble => "PromptAssemble",
            Self::PromptAssembled => "PromptAssembled",
            Self::ContextReady => "ContextReady",
            Self::ModelResolved => "ModelResolved",
            Self::PreModelSwitch => "PreModelSwitch",
            Self::PostModelSwitch => "PostModelSwitch",
            Self::PreModelRequest => "PreModelRequest",
            Self::PostModelRequest => "PostModelRequest",
            Self::RequestFinish => "RequestFinish",
            Self::ModelRequestFailed => "ModelRequestFailed",
            Self::PreToolUse => "PreToolUse",
            Self::PostToolUse => "PostToolUse",
            Self::PostToolUseFailure => "PostToolUseFailure",
            Self::PostToolBatch => "PostToolBatch",
            Self::PermissionRequest => "PermissionRequest",
            Self::PermissionDenied => "PermissionDenied",
            Self::FileChanged => "FileChanged",
            Self::PreCompact => "PreCompact",
            Self::PostCompact => "PostCompact",
            Self::TaskCreated => "TaskCreated",
            Self::TaskCompleted => "TaskCompleted",
            Self::WorktreeCreate => "WorktreeCreate",
            Self::WorktreeRemove => "WorktreeRemove",
            Self::Notification => "Notification",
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
                | Self::PermissionDenied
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
