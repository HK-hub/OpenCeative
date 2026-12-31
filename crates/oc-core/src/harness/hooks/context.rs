//! Hook 上下文：事件 + 作用域 + 类型化负载，并序列化为命令 Hook JSON 协议。

mod extra;

use serde_json::{Map, Value};

use super::event::HookEvent;
use super::payload::{
    CompactPayload, ContextPayload, EnvironmentPayload, HookPayload, ModelPayload,
    PermissionPayload, PromptPayload, SessionPayload, StepPayload, StopOutcome, StopPayload,
    SubagentPayload, ToolBatchPayload, ToolPayload, TurnPayload, UserPromptPayload,
};
use super::scope::HookScope;

/// 钩子上下文快照（不可变值对象）。
#[derive(Debug, Clone, PartialEq)]
pub struct HookContext {
    event: HookEvent,
    scope: HookScope,
    payload: HookPayload,
}

impl HookContext {
    /// 由事件、作用域与负载构造上下文（供扩展与测试使用）。
    pub fn new(event: HookEvent, scope: HookScope, payload: HookPayload) -> Self {
        Self {
            event,
            scope,
            payload,
        }
    }

    /// 会话启动上下文。
    pub fn session_start(scope: HookScope, source: impl Into<String>) -> Self {
        Self::new(
            HookEvent::SessionStart,
            scope,
            HookPayload::Session(SessionPayload::start(source)),
        )
    }

    /// 会话就绪上下文。
    pub fn session_ready(scope: HookScope, payload: SessionPayload) -> Self {
        Self::new(
            HookEvent::SessionReady,
            scope,
            HookPayload::Session(payload),
        )
    }

    /// 会话结束上下文。
    pub fn session_end(scope: HookScope, reason: impl Into<String>) -> Self {
        Self::new(
            HookEvent::SessionEnd,
            scope,
            HookPayload::Session(SessionPayload::end(reason)),
        )
    }

    /// 环境快照解析上下文。
    pub fn environment_resolved(scope: HookScope, payload: EnvironmentPayload) -> Self {
        Self::new(
            HookEvent::EnvironmentResolved,
            scope,
            HookPayload::Environment(payload),
        )
    }

    /// 工作目录变化上下文。
    pub fn cwd_changed(
        scope: HookScope,
        previous_cwd: impl Into<String>,
        reason: impl Into<String>,
    ) -> Self {
        Self::new(
            HookEvent::CwdChanged,
            scope,
            HookPayload::Cwd(super::payload::CwdPayload {
                previous_cwd: previous_cwd.into(),
                reason: reason.into(),
            }),
        )
    }

    /// turn 启动上下文。
    pub fn turn_start(scope: HookScope, payload: TurnPayload) -> Self {
        Self::new(HookEvent::TurnStart, scope, HookPayload::Turn(payload))
    }

    /// 逻辑 Step 开始前上下文。
    pub fn pre_step(scope: HookScope, payload: StepPayload) -> Self {
        Self::new(HookEvent::PreStep, scope, HookPayload::Step(payload))
    }

    /// 逻辑 Step 已开始观察上下文。
    pub fn step_started(scope: HookScope, payload: StepPayload) -> Self {
        Self::new(HookEvent::StepStarted, scope, HookPayload::Step(payload))
    }

    /// 逻辑 Step 已结束观察上下文。
    pub fn step_ended(scope: HookScope, payload: StepPayload) -> Self {
        Self::new(HookEvent::StepEnded, scope, HookPayload::Step(payload))
    }

    /// 用户提交 prompt 前上下文。
    pub fn user_prompt(scope: HookScope, prompt: impl Into<String>) -> Self {
        Self::user_prompt_with_attachments(scope, prompt, 0)
    }

    /// 带附件数量的用户提交上下文。
    pub fn user_prompt_with_attachments(
        scope: HookScope,
        prompt: impl Into<String>,
        attachment_count: usize,
    ) -> Self {
        Self::new(
            HookEvent::UserPromptSubmit,
            scope,
            HookPayload::UserPrompt(UserPromptPayload {
                prompt: prompt.into(),
                attachment_count,
            }),
        )
    }

    /// 系统提示词装配前上下文。
    pub fn prompt_assemble(scope: HookScope, payload: PromptPayload) -> Self {
        Self::new(
            HookEvent::PromptAssemble,
            scope,
            HookPayload::Prompt(payload),
        )
    }

    /// 系统提示词装配完成后上下文。
    pub fn prompt_assembled(scope: HookScope, payload: PromptPayload) -> Self {
        Self::new(
            HookEvent::PromptAssembled,
            scope,
            HookPayload::Prompt(payload),
        )
    }

    /// 上下文投影就绪上下文。
    pub fn context_ready(scope: HookScope, payload: ContextPayload) -> Self {
        Self::new(
            HookEvent::ContextReady,
            scope,
            HookPayload::Context(payload),
        )
    }

    /// 模型解析事件上下文。
    pub fn model_resolved(scope: HookScope, payload: ModelPayload) -> Self {
        Self::new(HookEvent::ModelResolved, scope, HookPayload::Model(payload))
    }

    /// 模型请求前上下文。
    pub fn pre_model_request(scope: HookScope, payload: ModelPayload) -> Self {
        Self::new(
            HookEvent::PreModelRequest,
            scope,
            HookPayload::Model(payload),
        )
    }

    /// 模型请求完成上下文。
    pub fn post_model_request(scope: HookScope, payload: ModelPayload) -> Self {
        Self::new(
            HookEvent::PostModelRequest,
            scope,
            HookPayload::Model(payload),
        )
    }

    /// 模型请求尝试结束（请求结算）上下文。
    pub fn request_finish(scope: HookScope, payload: ModelPayload) -> Self {
        Self::new(HookEvent::RequestFinish, scope, HookPayload::Model(payload))
    }

    /// 模型请求失败上下文。
    pub fn model_request_failed(scope: HookScope, payload: ModelPayload) -> Self {
        Self::new(
            HookEvent::ModelRequestFailed,
            scope,
            HookPayload::Model(payload),
        )
    }

    /// 工具执行前上下文。
    pub fn tool_pre(scope: HookScope, payload: ToolPayload) -> Self {
        Self::new(HookEvent::PreToolUse, scope, HookPayload::Tool(payload))
    }

    /// 工具执行成功上下文。
    pub fn tool_post(scope: HookScope, payload: ToolPayload) -> Self {
        Self::new(HookEvent::PostToolUse, scope, HookPayload::Tool(payload))
    }

    /// 工具执行失败上下文。
    pub fn tool_post_failure(scope: HookScope, payload: ToolPayload) -> Self {
        Self::new(
            HookEvent::PostToolUseFailure,
            scope,
            HookPayload::Tool(payload),
        )
    }

    /// 工具批次完成上下文。
    pub fn tool_batch(scope: HookScope, payload: ToolBatchPayload) -> Self {
        Self::new(
            HookEvent::PostToolBatch,
            scope,
            HookPayload::ToolBatch(payload),
        )
    }

    /// 审批请求上下文。
    pub fn permission_request(scope: HookScope, payload: PermissionPayload) -> Self {
        Self::new(
            HookEvent::PermissionRequest,
            scope,
            HookPayload::Permission(payload),
        )
    }

    /// 压缩前上下文。
    pub fn compact_pre(scope: HookScope, trigger: impl Into<String>) -> Self {
        Self::new(
            HookEvent::PreCompact,
            scope,
            HookPayload::Compact(CompactPayload::new(trigger)),
        )
    }

    /// 压缩后上下文。
    pub fn compact_post(scope: HookScope, payload: CompactPayload) -> Self {
        Self::new(HookEvent::PostCompact, scope, HookPayload::Compact(payload))
    }

    /// turn 结束上下文。
    pub fn stop(
        scope: HookScope,
        outcome: StopOutcome,
        last_assistant_message: Option<String>,
        stop_hook_active: bool,
    ) -> Self {
        Self::new(
            HookEvent::Stop,
            scope,
            HookPayload::Stop(StopPayload {
                outcome,
                last_assistant_message,
                stop_hook_active,
                error_code: None,
            }),
        )
    }

    /// turn 失败观察上下文。
    pub fn stop_failure(scope: HookScope, error_code: impl Into<String>) -> Self {
        Self::new(
            HookEvent::StopFailure,
            scope,
            HookPayload::Stop(StopPayload {
                outcome: StopOutcome::Failed,
                last_assistant_message: None,
                stop_hook_active: false,
                error_code: Some(error_code.into()),
            }),
        )
    }

    /// turn 取消观察上下文。
    pub fn interrupt(scope: HookScope) -> Self {
        Self::new(
            HookEvent::Interrupt,
            scope,
            HookPayload::Stop(StopPayload {
                outcome: StopOutcome::Cancelled,
                last_assistant_message: None,
                stop_hook_active: false,
                error_code: None,
            }),
        )
    }

    /// 子代理启动上下文。
    pub fn subagent_start(
        scope: HookScope,
        child_session_id: impl Into<String>,
        profile: Option<String>,
        model: Option<String>,
        parent_model: Option<String>,
    ) -> Self {
        Self::new(
            HookEvent::SubagentStart,
            scope,
            HookPayload::Subagent(SubagentPayload {
                child_session_id: child_session_id.into(),
                profile,
                model,
                parent_model,
                outcome: None,
            }),
        )
    }

    /// 子代理结束上下文。
    pub fn subagent_stop(
        scope: HookScope,
        child_session_id: impl Into<String>,
        profile: Option<String>,
        outcome: impl Into<String>,
    ) -> Self {
        Self::new(
            HookEvent::SubagentStop,
            scope,
            HookPayload::Subagent(SubagentPayload {
                child_session_id: child_session_id.into(),
                profile,
                model: None,
                parent_model: None,
                outcome: Some(outcome.into()),
            }),
        )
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

    /// 供 `matcher` 匹配的事件字段值。
    pub fn match_value(&self) -> Option<&str> {
        self.payload.match_value()
    }

    /// 终止事件负载（`Stop`/`StopFailure`/`Interrupt`）。
    pub fn stop_payload(&self) -> Option<&StopPayload> {
        match &self.payload {
            HookPayload::Stop(payload) => Some(payload),
            _ => None,
        }
    }

    /// 单工具事件负载。
    pub fn tool_payload(&self) -> Option<&ToolPayload> {
        match &self.payload {
            HookPayload::Tool(payload) => Some(payload),
            _ => None,
        }
    }

    /// 模型事件负载。
    pub fn model_payload(&self) -> Option<&ModelPayload> {
        match &self.payload {
            HookPayload::Model(payload) => Some(payload),
            _ => None,
        }
    }

    /// Step 生命周期负载。
    pub fn step_payload(&self) -> Option<&StepPayload> {
        match &self.payload {
            HookPayload::Step(payload) => Some(payload),
            _ => None,
        }
    }

    /// 序列化为命令 Hook 的 JSON stdin 协议（基础字段 + 负载字段平铺）。
    pub fn to_json(&self) -> Value {
        let mut object = Map::new();
        object.insert(
            "hook_event_name".to_owned(),
            Value::String(self.event.as_str().to_owned()),
        );
        object.insert(
            "session_id".to_owned(),
            Value::String(self.scope.session_id().to_owned()),
        );
        object.insert(
            "run_id".to_owned(),
            Value::String(self.scope.run_id().to_owned()),
        );
        object.insert(
            "turn_id".to_owned(),
            Value::String(self.scope.turn_id().to_owned()),
        );
        object.insert("cwd".to_owned(), Value::String(self.scope.cwd().to_owned()));
        if let Some(model) = self.scope.model() {
            object.insert("model".to_owned(), Value::String(model.to_owned()));
        }
        if let Some(provider) = self.scope.provider() {
            object.insert("provider".to_owned(), Value::String(provider.to_owned()));
        }
        if let Some(protocol) = self.scope.protocol() {
            object.insert("protocol".to_owned(), Value::String(protocol.to_owned()));
        }
        if let Some(mode) = self.scope.mode() {
            object.insert("mode".to_owned(), Value::String(mode.to_owned()));
        }
        if let Some(profile) = self.scope.agent_profile() {
            object.insert(
                "agent_profile".to_owned(),
                Value::String(profile.to_owned()),
            );
        }
        self.payload.write_json(&mut object);
        Value::Object(object)
    }
}
