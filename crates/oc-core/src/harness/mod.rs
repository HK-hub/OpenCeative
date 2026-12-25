//! Harness 运行时组件：Provider、工具执行管线、策略审批、上下文压缩、
//! Agent Loop 与 Turn 协调。
//!
//! 模块边界遵循 Ports & Adapters：应用层只依赖 trait，具体 Provider、
//! 存储与执行环境实现在组合根（[`Harness::new`]）装配。

use std::sync::Arc;

use crate::Store;
use crate::config_system::{ConfigResolver, ConfigService, DefaultConfigValidator};
use crate::domain::repositories::Repositories;

pub mod approval;
pub mod clock;
pub mod compaction;
pub mod context;
pub mod credentials;
pub mod driver;
pub mod error;
pub mod execution;
pub mod mcp;
pub mod policy;
pub mod provider;
pub mod settings;
pub mod telemetry;
pub mod tool_executor;
pub mod tool_schema;
pub mod tools;

pub use approval::{
    ApprovalBroker, ApprovalError, ApprovalGateway, ApprovalPrompt, AutoApprovalGateway,
    DEFAULT_APPROVAL_TTL_MS,
};
pub use clock::{Clock, IdGenerator, ManualClock, SystemClock, UuidIdGenerator};
pub use compaction::{
    CompactionEngine, CompactionError, CompactionFuture, CompactionOutcome, CompactionPolicy,
    CompactionRequest, CutPointSelector, DefaultCompactionEngine, ProviderSummaryGenerator,
    RecentTokenCutPointSelector, SummaryGenerator, SummaryInput, SummaryOutput,
};
pub use context::{
    ApproxTokenEstimator, CompactionSummaryFragment, ContextAssembler, ContextFragmentProvider,
    ContextProjection, ContextRequest, ConversationFragment, DefaultContextAssembler,
    SystemPromptFragment, TokenEstimator,
};
pub use credentials::{
    CompositeCredentialProvider, CredentialError, CredentialProvider, EnvCredentialProvider,
    FileCredentialProvider, SecretString, parse_credential_reference, redact_secret,
};
pub use driver::{
    AgentDriver, AgentLoop, AgentLoopFuture, LoopRequest, RecoveredRun, RecoveryAction,
    RecoveryReport, StateMachineAgentLoop, TurnCoordinator, TurnError, TurnGuard, TurnRegistry,
};
pub use error::HarnessError;
pub use execution::{
    CancelToken, ExecutionCapabilities, ExecutionEnvironment, ExecutionEnvironmentError,
    ExecutionEnvironmentKind, ExecutionEnvironmentRegistry, ExecutionEnvironmentResolver,
    ExecutionFuture, ExecutionHandle, ExecutionOutput, ExecutionRequest,
    NativeExecutionEnvironment, PreparedExecution, SandboxedExecutionEnvironment,
};
pub use mcp::{
    DefaultMcpClientManager, McpClientManager, McpConnectionInfo, McpError, McpFuture,
    McpHandshakeMode, McpProtocolEra, McpServerConfig, McpSession, McpSessionFactory,
    McpSessionOptions, McpToolAdapter, McpToolCallResult, McpToolDescriptor, McpTransportConfig,
    RmcpSession, RmcpSessionFactory, register_mcp_tools,
};
pub use policy::{
    DangerousCommandGuardrail, Guardrail, PathEscapeGuardrail, PolicyAction, PolicyDecision,
    PolicyEngine, PolicyEvaluator, PolicyInput, PolicyObligations, PolicyPipeline, PolicyRule,
    PolicyRuleScope, PolicyScope, PolicySubject, RulePolicyEvaluator, risk_label,
};
pub use provider::{
    AnthropicConfig, AnthropicMessagesProvider, ByteStream, CatalogError, ChatMessage,
    ChatProvider, ChatRequest, ChatResponse, ChatRole, ExponentialBackoffRetry, HttpTransport,
    MockProvider, ModelCapabilities, ModelCatalog, ModelDescriptor, OpenAiChatConfig,
    OpenAiChatProvider, OpenAiResponsesConfig, OpenAiResponsesProvider, ProviderConfig,
    ProviderError, ProviderErrorKind, ProviderEvent, ProviderFactory, ProviderFuture,
    ProviderProtocol, ProviderRegistry, ProviderStream, ProviderToolCall, ReqwestTransport,
    RetryPolicy, RetryingProvider, StaticModelCatalog, TokenUsage, ToolDefinition, TransportError,
    TransportRequest, TransportResponse, UnconfiguredProvider, collect_response,
    default_capabilities,
};
pub use settings::{HarnessSettings, HarnessSettingsError};
pub use telemetry::{
    FinishedSpan, HistogramSample, InMemoryTelemetry, NoopTelemetry, SpanAttributes, SpanHandle,
    SpanSpec, SpanStatus, TelemetrySink, TelemetrySnapshot,
};
pub use tool_executor::{
    DefaultToolExecutor, DefaultToolResultPolicy, ToolExecutionFuture, ToolExecutionRecord,
    ToolExecutionRequest, ToolExecutor, ToolExecutorDeps, ToolResultPolicy,
};
pub use tool_schema::{JsonSchemaValidator, ToolSchemaValidator};
pub use tools::{
    InMemoryToolRegistry, Tool, ToolCapabilities, ToolContext, ToolError, ToolOutput, ToolRegistry,
    ToolSpec,
};

/// Core 持有的 Harness 运行时依赖集合。
#[derive(Clone)]
pub struct Harness {
    /// 模型 Provider 端口。
    pub provider: Arc<dyn ChatProvider>,
    /// 工具注册表端口。
    pub tools: Arc<dyn ToolRegistry>,
    /// 策略评估器端口。
    pub policy: Arc<dyn PolicyEvaluator>,
    /// 工具执行器端口。
    pub executor: Arc<dyn ToolExecutor>,
    /// 上下文组装器端口。
    pub context: Arc<dyn ContextAssembler>,
    /// 压缩引擎端口。
    pub compaction: Arc<dyn CompactionEngine>,
    /// Harness 设置。
    pub settings: Arc<HarnessSettings>,
    /// 每会话至多一个运行中 turn 的协调器与恢复器。
    pub turns: Arc<TurnRegistry>,
    /// 遥测接收器。
    pub telemetry: Arc<dyn TelemetrySink>,
    /// 时钟端口。
    pub clock: Arc<dyn Clock>,
    /// 标识生成器端口。
    pub ids: Arc<dyn IdGenerator>,
    /// 已装配的仓储集合。
    pub repositories: Repositories,
    /// 执行环境解析器（读取数据库配置）。
    pub environment_resolver: Arc<ExecutionEnvironmentResolver>,
}

impl Harness {
    /// 使用数据库仓储与默认适配器装配 Harness。
    pub fn new(
        store: &Store,
        provider: Arc<dyn ChatProvider>,
        settings: HarnessSettings,
        approvals: Arc<dyn ApprovalGateway>,
    ) -> Result<Self, HarnessSettingsError> {
        settings.validate()?;
        let settings = Arc::new(settings);
        let repositories = store.repositories().clone();
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let ids: Arc<dyn IdGenerator> = Arc::new(UuidIdGenerator);
        let telemetry: Arc<dyn TelemetrySink> = Arc::new(InMemoryTelemetry::new());
        let estimator: Arc<dyn TokenEstimator> = Arc::new(ApproxTokenEstimator::default());
        let context: Arc<dyn ContextAssembler> =
            Arc::new(DefaultContextAssembler::builtin(Arc::clone(&estimator)));
        let compaction: Arc<dyn CompactionEngine> = Arc::new(DefaultCompactionEngine::new(
            repositories.messages.clone(),
            repositories.compactions.clone(),
            Arc::clone(&estimator),
            Arc::new(RecentTokenCutPointSelector),
            Arc::new(ProviderSummaryGenerator::new(Arc::clone(&provider))),
            Arc::clone(&clock),
        ));
        let config_resolver: Arc<dyn ConfigResolver> = Arc::new(ConfigService::new(
            Arc::new(store.clone()),
            Arc::new(DefaultConfigValidator),
        ));
        let environment_resolver = Arc::new(ExecutionEnvironmentResolver::new(
            Arc::new(ExecutionEnvironmentRegistry::builtin()),
            config_resolver,
        ));
        let tools: Arc<dyn ToolRegistry> = Arc::new(InMemoryToolRegistry::builtin_code());
        let policy: Arc<dyn PolicyEvaluator> = Arc::new(PolicyPipeline::builtin(Arc::new(
            PolicyEngine::default_code(),
        )));
        let result_policy = Arc::new(DefaultToolResultPolicy::new(
            settings.max_tool_output_chars,
            Some(repositories.spills.clone()),
        ));
        let executor: Arc<dyn ToolExecutor> =
            Arc::new(DefaultToolExecutor::new(ToolExecutorDeps {
                tools: Arc::clone(&tools),
                policy: Arc::clone(&policy),
                approvals,
                executions: Arc::clone(&environment_resolver),
                validator: Arc::new(JsonSchemaValidator),
                result_policy,
                events: repositories.events.clone(),
                approval_store: Some(repositories.approvals.clone()),
                settings: Arc::clone(&settings),
                clock: Arc::clone(&clock),
                ids: Arc::clone(&ids),
                telemetry: Arc::clone(&telemetry),
            }));
        let turns = Arc::new(TurnRegistry::with_recovery(
            repositories.run_snapshots.clone(),
            repositories.events.clone(),
            Arc::clone(&clock),
        ));
        Ok(Self {
            provider,
            tools,
            policy,
            executor,
            context,
            compaction,
            settings,
            turns,
            telemetry,
            clock,
            ids,
            repositories,
            environment_resolver,
        })
    }
}
