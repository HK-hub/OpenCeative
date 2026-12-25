//! Harness 运行时组件：Provider、工具、策略、审批与 Agent Driver。
//!
//! 模块边界遵循端口/适配器：`provider` 封装模型协议，`tools` 负责本地执行，
//! `policy`/`approval` 负责放行决策与人工确认，`driver` 只编排状态机与事件。

use std::sync::Arc;

pub mod approval;
pub mod compaction;
pub mod driver;
pub mod execution;
pub mod policy;
pub mod provider;
pub mod settings;
pub mod tools;

pub use approval::{
    ApprovalBroker, ApprovalError, ApprovalGateway, ApprovalPrompt, AutoApprovalGateway,
};
pub use compaction::{
    build_chat_messages, compact_session, estimate_context_tokens, estimate_tokens,
    needs_compaction,
};
pub use driver::{AgentDriver, HarnessError, TurnGuard, TurnRegistry};
pub use execution::{
    CancelToken, ExecutionCapabilities, ExecutionEnvironment, ExecutionEnvironmentError,
    ExecutionEnvironmentKind, ExecutionEnvironmentRegistry, ExecutionEnvironmentResolver,
    ExecutionFuture, ExecutionHandle, ExecutionOutput, ExecutionRequest,
    NativeExecutionEnvironment, PreparedExecution, SandboxedExecutionEnvironment,
};
pub use policy::{PolicyAction, PolicyEngine, PolicyRule};
pub use provider::{
    ChatMessage, ChatProvider, ChatRequest, ChatResponse, MockProvider, OpenAiChatConfig,
    OpenAiChatProvider, ProviderError, ProviderToolCall, TokenUsage, ToolDefinition,
    UnconfiguredProvider,
};
pub use settings::{HarnessSettings, HarnessSettingsError};
pub use tools::{Tool, ToolContext, ToolError, ToolOutput, ToolRegistry};

/// Core 持有的 Harness 运行时依赖集合。
#[derive(Clone)]
pub struct Harness {
    /// 模型 Provider 端口。
    pub provider: Arc<dyn ChatProvider>,
    /// 工具注册表。
    pub tools: Arc<ToolRegistry>,
    /// 工具调用策略。
    pub policy: Arc<PolicyEngine>,
    /// Harness 设置。
    pub settings: Arc<HarnessSettings>,
    /// 每会话至多一个运行中 turn 的注册表。
    pub turns: Arc<TurnRegistry>,
}

impl Harness {
    /// 使用指定 Provider 与 code 模式默认工具/策略创建 Harness。
    pub fn with_provider(provider: Arc<dyn ChatProvider>) -> Self {
        Self {
            provider,
            tools: Arc::new(ToolRegistry::builtin_code()),
            policy: Arc::new(PolicyEngine::default_code()),
            settings: Arc::new(HarnessSettings::default()),
            turns: Arc::new(TurnRegistry::new()),
        }
    }

    /// 使用指定 Provider 与显式 HarnessSettings 创建 Harness。
    pub fn with_provider_and_settings(
        provider: Arc<dyn ChatProvider>,
        settings: HarnessSettings,
    ) -> Result<Self, HarnessSettingsError> {
        settings.validate()?;
        Ok(Self {
            provider,
            tools: Arc::new(ToolRegistry::builtin_code()),
            policy: Arc::new(PolicyEngine::default_code()),
            settings: Arc::new(settings),
            turns: Arc::new(TurnRegistry::new()),
        })
    }
}
