//! Harness 运行时组件：Provider、工具执行管线、策略审批、上下文压缩、
//! Agent Loop 与 Turn 协调。
//!
//! 模块边界遵循 Ports & Adapters：应用层只依赖 trait，具体 Provider、
//! 存储与执行环境实现在组合根（[`Harness::new`]）装配。

pub mod approval;
mod assembly;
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
pub mod search;
pub mod settings;
pub mod telemetry;
pub mod terminal;
pub mod tool_executor;
pub mod tool_schema;
pub mod tools;
pub mod web;

pub use approval::{
    ApprovalBroker, ApprovalError, ApprovalGateway, ApprovalPrompt, AutoApprovalGateway,
    DEFAULT_APPROVAL_TTL_MS,
};
pub use assembly::Harness;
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
    ExposeSecret, FileCredentialProvider, SecretString, parse_credential_reference, redact_secret,
};
pub use driver::{
    AgentDriver, AgentLoop, AgentLoopFuture, LoopRequest, RecoveredRun, RecoveryAction,
    RecoveryReport, StateMachineAgentLoop, TurnCoordinator, TurnError, TurnGuard, TurnRegistry,
};
pub use error::HarnessError;
pub use execution::{
    CancelToken, DEFAULT_PTY_CAPTURE_BYTES, DEFAULT_TERMINAL_COLS, DEFAULT_TERMINAL_ROWS,
    ExecutionCapabilities, ExecutionEnvironment, ExecutionEnvironmentError,
    ExecutionEnvironmentKind, ExecutionEnvironmentRegistry, ExecutionEnvironmentResolver,
    ExecutionFuture, ExecutionHandle, ExecutionMode, ExecutionOutput, ExecutionRequest,
    MAX_PTY_CAPTURE_BYTES, MAX_TERMINAL_DIMENSION, MIN_PTY_CAPTURE_BYTES,
    NativeExecutionEnvironment, PreparedExecution, SandboxedExecutionEnvironment, TerminalSize,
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
    AnthropicConfig, AnthropicMessagesProvider, AtomicCircuitBreaker, ByteStream,
    CatalogCostCalculator, CatalogError, ChatMessage, ChatProvider, ChatRequest, ChatResponse,
    ChatRole, CircuitBreaker, CircuitBreakerSettings, CircuitBreakerState, CircuitBreakingProvider,
    CircuitKey, CircuitOutcome, CircuitPermit, CircuitSnapshot, CostCalculator, CostEstimate,
    CostLedger, CostRecorder, CostSource, CostSummary, ExponentialBackoffRetry,
    GovernorRateLimiter, HttpTransport, InMemoryCostLedger, MockProvider, ModelCapabilities,
    ModelCatalog, ModelCostSummary, ModelDescriptor, NoopCircuitBreaker, NoopRateLimiter,
    OpenAiChatConfig, OpenAiChatProvider, OpenAiResponsesConfig, OpenAiResponsesProvider,
    ProviderConfig, ProviderError, ProviderErrorKind, ProviderEvent, ProviderFactory,
    ProviderFuture, ProviderIdentity, ProviderProtocol, ProviderRegistry,
    ProviderResilienceSettings, ProviderResilienceSettingsError, ProviderStream, ProviderToolCall,
    RateLimitDimension, RateLimitKey, RateLimitSettings, RateLimitedProvider, RateLimiter,
    ReqwestTransport, RetryPolicy, RetrySettings, RetryingProvider, StaticModelCatalog, TokenUsage,
    ToolDefinition, TransportError, TransportRequest, TransportResponse, UnconfiguredProvider,
    build_default_cost_recorder, build_rate_limiter, build_resilient_provider, collect_response,
    default_capabilities, rate_limit_keys,
};
pub use search::{
    GlobRequest, GlobResult, GrepLine, GrepRequest, GrepResult, RipgrepSearch, SearchBackend,
    SearchError, SearchFuture,
};
pub use settings::{HarnessSettings, HarnessSettingsError};
pub use telemetry::{
    FinishedSpan, HistogramSample, InMemoryTelemetry, NoopTelemetry, SpanAttributes, SpanHandle,
    SpanSpec, SpanStatus, TelemetrySink, TelemetrySnapshot,
};
pub use terminal::{
    HostPlatform, MAX_TERMINAL_SHELL_PATH_CHARS, ResolvedShell, ShellFlavor, ShellResolver,
    SystemShellResolver, TerminalShell, TerminalShellError,
};
pub use tool_executor::{
    DefaultToolExecutor, DefaultToolResultPolicy, ToolExecutionFuture, ToolExecutionRecord,
    ToolExecutionRequest, ToolExecutor, ToolExecutorDeps, ToolResultPolicy,
};
pub use tool_schema::{JsonSchemaValidator, ToolSchemaValidator};
pub use tools::{
    BuiltinToolDeps, DirEntryInfo, InMemoryToolRegistry, PathKind, StdWorkspaceFs, Tool,
    ToolCapabilities, ToolContext, ToolError, ToolOutput, ToolRegistry, ToolSpec, WorkspaceFs,
};
pub use web::{
    BraveSearchProvider, CompositeWebSearchBackend, DuckDuckGoSearchProvider, ExaSearchProvider,
    FirecrawlSearchProvider, PerplexitySearchProvider, ReqwestWebFetcher, TavilySearchProvider,
    WebFetchError, WebFetchRequest, WebFetchResponse, WebFetcher, WebFuture, WebSearchAutoRequest,
    WebSearchAutoSettings, WebSearchAutoStrategy, WebSearchBackend, WebSearchError,
    WebSearchProvider, WebSearchProviderId, WebSearchProviderInfo, WebSearchProviderSettings,
    WebSearchRequest, WebSearchResponse, WebSearchResult, WebSearchSelection, WebSearchSettings,
    WebSearchSettingsError, WebSearchTarget, is_public_ip, validate_public_url,
};
