//! Hook 负载枚举与 matcher/JSON 适配。

mod extended;
mod json;
mod structures;

pub use extended::{
    ConfigChangePayload, FileChangedPayload, InstructionsPayload, ModelSwitchPayload,
    NotificationPayload, TaskPayload, WorktreePayload,
};
pub use structures::{
    CompactPayload, ContextPayload, CwdPayload, EnvironmentPayload, ModelPayload,
    PermissionPayload, PromptPayload, SessionPayload, StepPayload, StopOutcome, StopPayload,
    SubagentPayload, ToolBatchItemPayload, ToolBatchPayload, ToolPayload, TurnPayload,
    UserPromptPayload,
};

use serde_json::{Map, Value};

/// Hook 事件负载：按事件域携带最小必要上下文。
#[derive(Debug, Clone, PartialEq)]
pub enum HookPayload {
    /// 会话生命周期事件。
    Session(SessionPayload),
    /// 指令文件加载事件。
    Instructions(InstructionsPayload),
    /// 环境快照事件。
    Environment(EnvironmentPayload),
    /// 工作目录变化事件。
    Cwd(CwdPayload),
    /// 配置热重载事件。
    ConfigChange(ConfigChangePayload),
    /// turn 启动事件。
    Turn(TurnPayload),
    /// 逻辑 Step 生命周期事件。
    Step(StepPayload),
    /// 用户提交事件。
    UserPrompt(UserPromptPayload),
    /// 提示词装配事件。
    Prompt(PromptPayload),
    /// 模型生命周期事件。
    Model(ModelPayload),
    /// 模型切换事件。
    ModelSwitch(ModelSwitchPayload),
    /// 上下文就绪事件。
    Context(ContextPayload),
    /// 单工具事件。
    Tool(ToolPayload),
    /// 工具批次事件。
    ToolBatch(ToolBatchPayload),
    /// 权限审批事件。
    Permission(PermissionPayload),
    /// 文件变更事件。
    FileChanged(FileChangedPayload),
    /// 上下文压缩事件。
    Compact(CompactPayload),
    /// 任务生命周期事件。
    Task(TaskPayload),
    /// worktree 生命周期事件。
    Worktree(WorktreePayload),
    /// 通知事件。
    Notification(NotificationPayload),
    /// turn 终止事件。
    Stop(StopPayload),
    /// 子代理事件。
    Subagent(SubagentPayload),
}

impl HookPayload {
    /// 工具/权限事件返回工具名，其余事件返回 `None`。
    pub fn tool_name(&self) -> Option<&str> {
        match self {
            Self::Tool(payload) => Some(payload.tool_name.as_str()),
            Self::Permission(payload) => Some(payload.tool_name.as_str()),
            _ => None,
        }
    }

    /// 返回供配置化 `matcher` 正则匹配的字段值。
    ///
    /// 工具/权限事件匹配工具名；会话匹配 source/reason；目录变化匹配原因；
    /// 压缩匹配 trigger；子代理匹配画像；模型事件匹配模型；终止事件匹配错误码或结果。
    pub fn match_value(&self) -> Option<&str> {
        match self {
            Self::Tool(payload) => Some(payload.tool_name.as_str()),
            Self::Permission(payload) => Some(payload.tool_name.as_str()),
            Self::Session(payload) => payload.source.as_deref().or(payload.reason.as_deref()),
            Self::Instructions(payload) => Some(payload.file_path.as_str()),
            Self::Cwd(payload) => Some(payload.reason.as_str()),
            Self::ConfigChange(payload) => Some(payload.source.as_str()),
            Self::Compact(payload) => Some(payload.trigger.as_str()),
            Self::Subagent(payload) => payload.profile.as_deref().or(payload.outcome.as_deref()),
            Self::Model(payload) => (!payload.model.is_empty()).then_some(payload.model.as_str()),
            Self::Step(payload) => (!payload.model.is_empty()).then_some(payload.model.as_str()),
            Self::ModelSwitch(payload) => Some(payload.to_model.as_str()),
            Self::FileChanged(payload) => Some(payload.path.as_str()),
            Self::Task(payload) => payload
                .task_id
                .as_deref()
                .or(Some(payload.subject.as_str())),
            Self::Worktree(payload) => Some(payload.name.as_str()),
            Self::Notification(payload) => Some(payload.kind.as_str()),
            Self::Stop(payload) => payload
                .error_code
                .as_deref()
                .or(Some(payload.outcome.as_str())),
            _ => None,
        }
    }

    /// 将负载字段写入命令 Hook 的 JSON 对象。
    pub fn write_json(&self, object: &mut Map<String, Value>) {
        json::write(self, object);
    }

    /// 将负载转换为 JSON 值（诊断与测试）。
    pub fn to_json(&self) -> Value {
        let mut object = Map::new();
        self.write_json(&mut object);
        Value::Object(object)
    }
}
