//! Hook 负载枚举与 matcher/JSON 适配。

mod json;
mod structures;

pub use structures::{
    CompactPayload, ContextPayload, CwdPayload, EnvironmentPayload, ModelPayload,
    PermissionPayload, PromptPayload, SessionPayload, StopOutcome, StopPayload, SubagentPayload,
    ToolBatchItemPayload, ToolBatchPayload, ToolPayload, TurnPayload, UserPromptPayload,
};

use serde_json::{Map, Value};

/// Hook 事件负载：按事件域携带最小必要上下文。
#[derive(Debug, Clone, PartialEq)]
pub enum HookPayload {
    /// 会话生命周期事件。
    Session(SessionPayload),
    /// 环境快照事件。
    Environment(EnvironmentPayload),
    /// 工作目录变化事件。
    Cwd(CwdPayload),
    /// turn 启动事件。
    Turn(TurnPayload),
    /// 用户提交事件。
    UserPrompt(UserPromptPayload),
    /// 提示词装配事件。
    Prompt(PromptPayload),
    /// 模型生命周期事件。
    Model(ModelPayload),
    /// 上下文就绪事件。
    Context(ContextPayload),
    /// 单工具事件。
    Tool(ToolPayload),
    /// 工具批次事件。
    ToolBatch(ToolBatchPayload),
    /// 权限审批事件。
    Permission(PermissionPayload),
    /// 上下文压缩事件。
    Compact(CompactPayload),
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
            Self::Cwd(payload) => Some(payload.reason.as_str()),
            Self::Compact(payload) => Some(payload.trigger.as_str()),
            Self::Subagent(payload) => payload.profile.as_deref().or(payload.outcome.as_deref()),
            Self::Model(payload) => (!payload.model.is_empty()).then_some(payload.model.as_str()),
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
