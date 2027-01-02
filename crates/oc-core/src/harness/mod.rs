//! Harness 运行时组件：Provider、工具执行管线、策略审批、上下文压缩、
//! Agent Loop 与 Turn 协调。
//!
//! 模块边界遵循 Ports & Adapters：应用层只依赖 trait，具体 Provider、
//! 存储与执行环境实现在组合根（[`Harness::new`]）装配。

pub mod agent;
pub mod approval;
mod assembly;
pub mod background;
pub mod budget;
pub mod checkpoint;
pub mod clock;
pub mod compaction;
pub mod context;
pub mod credentials;
pub mod cron;
pub mod discovery;
pub mod driver;
pub mod error;
pub mod eval;
pub mod event_trigger;
pub mod execution;
pub mod goal;
pub mod hooks;
pub mod inbox;
pub mod lease;
pub mod mcp;
pub mod memory;
pub mod mode;
pub mod model_policy;
pub mod outbox;
pub mod policy;
pub mod prompt_input;
pub mod prompts;
pub mod provider;
pub mod question;
pub mod recovery;
pub mod search;
pub mod session_fork;
pub mod session_runner;
pub mod session_scope;
pub mod settings;
pub mod shell;
pub mod side_question;
pub mod sidecar;
pub mod skills;
pub mod subagent;
pub mod tasks;
pub mod team;
pub mod telemetry;
pub mod terminal;
pub mod terminal_session;
pub mod todo;
pub mod tool_executor;
pub mod tool_schema;
pub mod tools;
pub mod web;
pub mod workspace_diff;
pub mod workspace_roots;
pub mod workspace_search;
pub mod worktree;

pub use crate::domain::repositories::WakeSource;
pub use agent::{
    Agent, AgentBuildContext, AgentDefinition, AgentKind, AgentRegistry, ReActAgent,
    ReActAgentBuilder, ReActCore, ScopedToolRegistry, validate_definition,
};
pub use approval::{
    ApprovalBroker, ApprovalError, ApprovalGateway, ApprovalPrompt, ApprovalScope,
    AutoApprovalGateway, DEFAULT_APPROVAL_TTL_MS,
};
pub use assembly::Harness;
pub(crate) use assembly::build_environment_resolver;
pub use background::{
    BackgroundCompletion, BackgroundCompletionSink, BackgroundError, BackgroundFuture,
    BackgroundOutput, BackgroundRuntime, BackgroundSettings, BackgroundStartRequest,
    BackgroundStatus, BackgroundTaskFinish, BackgroundTaskManager, BackgroundTaskRecord,
    BackgroundTaskSnapshot, DefaultBackgroundCompletionSink, DefaultBackgroundTaskManager,
};
pub use budget::{
    BudgetExceeded, BudgetKind, BudgetLimits, BudgetManager, BudgetSnapshot, BudgetUsage,
    BudgetUsageUpdate, InMemoryBudgetManager,
};
pub use checkpoint::{
    CheckpointError, CheckpointFuture, CheckpointManager, CheckpointManagerDeps,
    CheckpointRestoreOutcome, CheckpointSettings, CheckpointSettingsError,
    DefaultCheckpointManager, GitShadowWorkspaceSnapshotBackend, RestoreCheckpointRequest,
    RestorePolicy, SnapshotCapture, SnapshotChange, SnapshotChangeKind, SnapshotPolicy,
    SnapshotRef, SnapshotRestoreReport, TurnCheckpointContext, WorkspaceSnapshotBackend,
    default_app_data_dir,
};
pub use clock::{Clock, IdGenerator, ManualClock, SystemClock, UuidIdGenerator};
pub use compaction::{
    CompactionEngine, CompactionEngineDeps, CompactionError, CompactionFuture, CompactionOutcome,
    CompactionPolicy, CompactionReason, CompactionRequest, CompactionSignal, CompactionTrigger,
    CutPointSelector, DefaultCompactionEngine, DisabledCompactionTrigger, ProviderSummaryGenerator,
    RecentTokenCutPointSelector, SummaryGenerator, SummaryInput, SummaryOutput,
    ThresholdCompactionTrigger, build_compaction_trigger,
};
pub use context::{
    CompactionSummaryFragment, ContextAssembler, ContextBudgetInput, ContextBudgetPlan,
    ContextBudgetPlanner, ContextFragmentProvider, ContextProjection, ContextRequest,
    ConversationFragment, DefaultContextAssembler, DefaultContextBudgetPlanner,
    DefaultPromptCacheStrategy, DisabledPromptCacheStrategy, EnvironmentContext,
    EnvironmentContextProvider, EnvironmentFragment, FileProjectInstructionsLoader, GoalFragment,
    InstructionDocument, ProjectInstructions, ProjectInstructionsFragment,
    ProjectInstructionsLoader, PromptCacheRequest, PromptCacheStrategy,
    SystemEnvironmentContextProvider, SystemPromptFragment, TiktokenTokenEstimator, TodoFragment,
    TokenEstimator, build_prompt_cache_strategy, prune_tool_results,
};
pub use credentials::{
    CREDENTIAL_REF_SCHEME, CREDENTIAL_SCHEME_ENV, CREDENTIAL_SCHEME_FILE,
    CREDENTIAL_SCHEME_KEYRING, CompositeCredentialProvider, CredentialError, CredentialProvider,
    EnvCredentialProvider, ExposeSecret, FileCredentialProvider, KeyringCredentialProvider,
    KeyringStore, MAX_KEYRING_PART_CHARS, OsKeyringStore, SecretString, parse_credential_reference,
    parse_keyring_locator, redact_secret,
};
pub use cron::{
    CronCreateRequest, CronDraft, CronError, CronFuture, CronOutcome, CronRun, CronRunFinish,
    CronRunStart, CronRunStatus, CronRuntime, CronSchedule, CronScheduleTransition, CronScheduler,
    CronSettings, CronStatus, CronTickReport, CronUpdateRequest, DEFAULT_CRON_MAX_AGE_DAYS,
    DEFAULT_CRON_MAX_CONCURRENT, DEFAULT_CRON_MAX_SCHEDULES, DEFAULT_CRON_NAME,
    DEFAULT_CRON_NAME_CHARS, DEFAULT_CRON_POLL_INTERVAL_MS, DEFAULT_CRON_TIMEZONE,
    DefaultCronScheduler, LATE_AFTER_MS, MAX_CRON_ERROR_CHARS, MAX_CRON_EXPRESSION_CHARS,
    MAX_CRON_MAX_AGE_DAYS, MAX_CRON_MAX_CONCURRENT, MAX_CRON_MAX_SCHEDULES, MAX_CRON_NAME_CHARS,
    MAX_CRON_POLL_INTERVAL_MS, MAX_CRON_PROMPT_CHARS, MAX_CRON_PROMPT_PREVIEW_CHARS,
    MIN_CRON_POLL_INTERVAL_MS, UnattendedApproval, run_cron_worker,
};
pub use driver::{
    AgentLoop, AgentLoopDeps, AgentLoopFactory, AgentLoopFactoryDeps, AgentLoopFuture,
    CrashRecoveryAction, LoopRequest, LoopRuntime, LoopRuntimeDeps, RecoveredRun, RecoveryReport,
    StateMachineAgentLoop, TurnCoordinator, TurnError, TurnGuard, TurnRegistry,
};
pub use error::HarnessError;
pub use eval::{
    AssertionInput, CassetteEvalProviderFactory, DefaultEvalRunner, EvalAssertions, EvalError,
    EvalFuture, EvalJudge, EvalJudgeRequest, EvalJudgeVerdict, EvalProviderFactory,
    EvalProviderHandle, EvalReport, EvalRunner, EvalRunnerOptions, EvalScenario,
    EvalScenarioResult, EvalSettingsOverride, EvalSloThresholds, EvalStoreFactory, EvalSuite,
    EvalSummary, EvalTrialSummary, EvalTrials, ExpectedFile, FileScenarioLoader, NoopEvalJudge,
    ProviderEvalJudge, ScenarioLoader, evaluate_assertions, parse_verdict, pass_at_k,
    percentile_ms, render_markdown, summarize, validate_scenario_id,
    validate_workspace_relative_path,
};
pub use execution::sandbox::{
    BubblewrapBackend, ContainerBackend, ContainerRuntime, DEFAULT_GVISOR_RUNTIME,
    DEFAULT_KATA_RUNTIME, FirejailBackend, GvisorBackend, KataBackend, LandlockBackend,
    PathSandboxProbe, SandboxBackend, SandboxBackendId, SandboxCapabilities, SandboxExecBackend,
    SandboxFilesystem, SandboxNetwork, SandboxPolicy, SandboxProbe, SandboxRegistry,
    WindowsAppContainerBackend, WindowsJobBackend,
};
pub use execution::{
    CancelToken, DEFAULT_PTY_CAPTURE_BYTES, DEFAULT_TERMINAL_COLS, DEFAULT_TERMINAL_ROWS,
    ExecutionCapabilities, ExecutionEnvironment, ExecutionEnvironmentError,
    ExecutionEnvironmentKind, ExecutionEnvironmentRegistry, ExecutionEnvironmentResolver,
    ExecutionFuture, ExecutionHandle, ExecutionMode, ExecutionOutput, ExecutionRequest,
    MAX_PTY_CAPTURE_BYTES, MAX_TERMINAL_DIMENSION, MIN_PTY_CAPTURE_BYTES,
    NativeExecutionEnvironment, PreparedExecution, SandboxedExecutionEnvironment, StreamingProcess,
    TerminalSize,
};
pub use goal::{
    DEFAULT_GOAL_BLOCKED_AFTER_TURNS, DEFAULT_GOAL_MAX_OBJECTIVE_CHARS, DEFAULT_GOAL_MAX_TURNS,
    DEFAULT_GOAL_NO_PROGRESS_TURNS, DefaultGoalManager, GOAL_TOOLS, GoalAgentUpdateRequest,
    GoalContinuationPolicy, GoalError, GoalFuture, GoalJudge, GoalJudgeContext, GoalJudgeVerdict,
    GoalManager, GoalSetRequest, GoalSettings, GoalSettingsError, GoalTurnDecision,
    GoalTurnOutcome, GoalTurnRecord, MAX_GOAL_TURNS, ModelReportedContinuationPolicy,
    NoopGoalJudge, ProviderGoalJudge, escape_untrusted, is_goal_tool, parse_goal_verdict,
    render_goal_context, render_goal_continuation,
};
pub use hooks::{
    AsyncEventListener, AuditHook, CommandHookRunner, CompactPayload, ConfigChangePayload,
    ContextPayload, CwdPayload, EnvironmentPayload, EventListener, FileChangedPayload,
    HOOK_SESSION_END_REASON_SHUTDOWN, HookCommandConfig, HookContext, HookEvent, HookExecutionMode,
    HookFailureMode, HookFuture, HookOutcome, HookPayload, HookRegistry, HookScope, HookVerdict,
    HooksSettings, InstructionsPayload, ListenerMode, ModelPayload, ModelSwitchPayload,
    NamedHookOutcome, NotificationPayload, PermissionPayload, PromptPayload, RecordingHook,
    SessionPayload, StepPayload, StopOutcome, StopPayload, SubagentPayload, SyncEventListener,
    TaskPayload, ToolBatchItemPayload, ToolBatchPayload, ToolPayload, TurnPayload,
    UserPromptPayload, WorktreePayload,
};
pub use inbox::{
    DEFAULT_INBOX_MAX_ATTACHMENTS, DEFAULT_INBOX_MAX_CONTENT_CHARS,
    DEFAULT_INBOX_MAX_PENDING_ITEMS, DEFAULT_INBOX_MAX_TERMINAL_ITEMS, DefaultInboxService,
    InboxError, InboxFuture, InboxService, InboxServiceDeps, InboxSettings, InboxSettingsError,
    MAX_INBOX_MAX_ATTACHMENTS, MAX_INBOX_MAX_CONTENT_CHARS, MAX_INBOX_MAX_PENDING_ITEMS,
    MAX_INBOX_MAX_TERMINAL_ITEMS,
};
pub use lease::{
    DEFAULT_LEASE_RENEW_INTERVAL_MS, DEFAULT_LEASE_TTL_MS, LeaseGuard, LeaseSettings,
    MAX_LEASE_RENEW_INTERVAL_MS, MAX_LEASE_TTL_MS, MIN_LEASE_RENEW_INTERVAL_MS, MIN_LEASE_TTL_MS,
    WorkerLease,
};
pub use mcp::{
    DefaultMcpClientManager, DenyMcpServerRequestHandler, McpCatalogChangeSink, McpCatalogKind,
    McpClientCapabilities, McpClientManager, McpConnectionInfo, McpElicitationAction,
    McpElicitationBroker, McpElicitationRequest, McpElicitationResponse, McpError, McpFuture,
    McpHandshakeMode, McpOAuthConfig, McpOAuthFlow, McpPromptArgument, McpPromptDescriptor,
    McpPromptMessage, McpPromptResult, McpProtocolEra, McpResourceContent, McpResourceDescriptor,
    McpResourceReadResult, McpResourceTemplateDescriptor, McpSamplingMessage, McpSamplingRequest,
    McpSamplingResponse, McpServerCapabilities, McpServerConfig, McpServerRequestHandler,
    McpSession, McpSessionFactory, McpSessionOptions, McpSettings, McpToolAdapter,
    McpToolCallResult, McpToolDescriptor, McpToolSyncHandle, McpToolSyncService,
    McpTransportConfig, ProviderMcpServerRequestHandler, RmcpSession, RmcpSessionFactory,
    register_mcp_tools,
};
pub use mode::{ModeCapability, ModeRegistry, builtin_modes};
pub use model_policy::{
    MAX_MODEL_POLICY_CHARS, ModelExecutionPolicy, ModelSelectionSource, validate_model,
};
pub use outbox::{
    ConfigChangeNotifier, DEFAULT_OUTBOX_BATCH_SIZE, DEFAULT_OUTBOX_MAX_ATTEMPTS,
    DEFAULT_OUTBOX_POLL_INTERVAL_MS, DEFAULT_OUTBOX_RETRY_BASE_DELAY_MS,
    DEFAULT_OUTBOX_RETRY_MAX_DELAY_MS, DefaultOutboxDispatcher, MAX_OUTBOX_BATCH_SIZE,
    MAX_OUTBOX_MAX_ATTEMPTS, MAX_OUTBOX_POLL_INTERVAL_MS, MAX_OUTBOX_RETRY_BASE_DELAY_MS,
    MAX_OUTBOX_RETRY_MAX_DELAY_MS, MIN_OUTBOX_POLL_INTERVAL_MS, MIN_OUTBOX_RETRY_BASE_DELAY_MS,
    MIN_OUTBOX_RETRY_MAX_DELAY_MS, OUTBOX_TOPIC_CONFIG_CHANGED, OutboxDispatchReport,
    OutboxDispatcher, OutboxError, OutboxFuture, OutboxHandler, OutboxHandlerError, OutboxSettings,
    run_outbox_worker,
};
pub use policy::{
    DangerousCommandGuardrail, Guardrail, PathEscapeGuardrail, PolicyAction, PolicyDecision,
    PolicyEvaluator, PolicyInput, PolicyObligations, PolicyPipeline, PolicyRule, PolicyRuleScope,
    PolicyScope, PolicySubject, RulePolicyEvaluator, default_code_rules, risk_label,
};
pub use prompt_input::{
    CommandCatalog, CommandDefinition, CommandSource, DefaultPromptInputResolver,
    FileCommandCatalog, PromptInputError, PromptInputRequest, PromptInputResolver,
    PromptInputSettings, PromptSkillActivation, ResolvedPromptInput,
};
pub use prompts::{
    BuiltinPrompt, DEFAULT_PROMPT_TEMPLATE, IDENTITY_HEADER, PromptCategory, PromptRegistry,
    PromptTemplate, PromptVariables, builtin_registry, builtin_templates, compose, format_utc_date,
    render_template,
};
pub use provider::{
    AnthropicConfig, AnthropicMessagesProvider, AtomicCircuitBreaker, ByteStream, CASSETTE_VERSION,
    Cassette, CassetteError, CassetteFuture, CassetteId, CassetteInteraction, CassetteOutcome,
    CassetteProvider, CassetteRequestCanonicalizer, CassetteStore, CatalogCostCalculator,
    CatalogError, ChatContentPart, ChatMessage, ChatProvider, ChatRequest, ChatResponse, ChatRole,
    CircuitBreaker, CircuitBreakerSettings, CircuitBreakerState, CircuitBreakingProvider,
    CircuitKey, CircuitOutcome, CircuitPermit, CircuitSnapshot, CostCalculator, CostError,
    CostEstimate, CostFuture, CostLedger, CostRecordRequest, CostRecorder, CostSource, CostSummary,
    DATE_PLACEHOLDER, ExponentialBackoffRetry, FileCassetteStore, GovernorRateLimiter,
    HttpTransport, IdentityCanonicalizer, ImageDetail, InMemoryCassetteStore, InMemoryCostLedger,
    MockProvider, ModelCapabilities, ModelCatalog, ModelCostSummary, ModelDescriptor,
    NoopCircuitBreaker, NoopRateLimiter, OpenAiChatConfig, OpenAiChatProvider,
    OpenAiResponsesConfig, OpenAiResponsesProvider, PathSubstitutionCanonicalizer, PromptCachePlan,
    ProviderConfig, ProviderError, ProviderErrorKind, ProviderEvent, ProviderFactory,
    ProviderFuture, ProviderIdentity, ProviderProtocol, ProviderRegistry,
    ProviderResilienceSettings, ProviderResilienceSettingsError, ProviderStream, ProviderToolCall,
    RateLimitDimension, RateLimitKey, RateLimitSettings, RateLimitedProvider, RateLimiter,
    ReasoningBlock, ReasoningKind, RepositoryCostLedger, ReqwestTransport, RetryPolicy,
    RetrySettings, RetryingProvider, StaticModelCatalog, StructuredOutputSpec, TokenCount,
    TokenCountSource, TokenUsage, ToolDefinition, TransportError, TransportRequest,
    TransportResponse, UnconfiguredProvider, WORKSPACE_PLACEHOLDER, aggregate_records,
    build_persistent_cost_recorder, build_rate_limiter, build_resilient_provider, collect_response,
    default_capabilities, rate_limit_keys,
};
pub use question::{
    DEFAULT_QUESTION_TIMEOUT_MS, MAX_CUSTOM_ANSWER_CHARS, MAX_OPTION_CONTENT_CHARS,
    MAX_OPTION_ID_CHARS, MAX_OPTION_TITLE_CHARS, MAX_OPTIONS_PER_QUESTION,
    MAX_QUESTION_DESCRIPTION_CHARS, MAX_QUESTION_ID_CHARS, MAX_QUESTION_TIMEOUT_MS,
    MAX_QUESTION_TITLE_CHARS, MAX_QUESTIONS, MAX_SUPPLEMENT_CHARS, MIN_QUESTION_TIMEOUT_MS,
    QUESTION_STATUS_CANCELLED, QUESTION_STATUS_EXPIRED, QUESTION_STATUS_PENDING,
    QUESTION_STATUS_RESOLVED, QUESTION_TIMEOUT_DISABLED_MS, QuestionBroker, QuestionError,
    QuestionGateway, QuestionRecord, QuestionRequest, QuestionResolveOutcome, QuestionSettings,
    QuestionSettingsError, QuestionStatus, validate_answers, validate_questions,
};
pub use recovery::{
    DEFAULT_ESCALATED_MAX_OUTPUT_TOKENS, DefaultFailureClassifier, DefaultRecoveryPolicy,
    FailureClassifier, FailureKind, RecoveryAction, RecoveryDecision, RecoveryInput,
    RecoveryPolicy, RecoveryReason, RecoverySettings, RecoverySettingsError, RecoveryState,
};
pub use search::{
    GlobRequest, GlobResult, GrepLine, GrepRequest, GrepResult, RipgrepSearch, SearchBackend,
    SearchError, SearchFuture,
};
pub use session_fork::{
    DefaultSessionForkService, ForkError, ForkFuture, ForkWorkspacePlan, ForkWorkspaceProvisioner,
    GitForkWorkspaceProvisioner, ProvisionedWorkspace, SessionForkDeps, SessionForkService,
};
pub use session_runner::{
    DefaultSessionRunner, SessionRecoveryReport, SessionRunner, SessionRunnerDeps,
    SessionRunnerFuture, SessionTurnPermit,
};
pub use session_scope::{
    ConfigScopeResolver, PassthroughScopeResolver, ResolvedSessionScope, SessionSettingsResolver,
};
pub use settings::{
    HarnessSettings, HarnessSettingsError, LiveSettings, SettingsOverrides, SettingsProvider,
    TransformedSettings,
};
pub use shell::{
    DEFAULT_SHELL_MAX_COMMAND_CHARS, DEFAULT_SHELL_MAX_CONCURRENT_PER_SESSION, DefaultUserShell,
    MAX_SHELL_MAX_COMMAND_CHARS, MAX_SHELL_MAX_CONCURRENT_PER_SESSION, ShellError, ShellFuture,
    ShellSettings, ShellSettingsError, UserShell, UserShellDeps, UserShellRequest, UserShellResult,
    UserShellStatus,
};
pub use side_question::{
    DEFAULT_SIDE_QUESTION_MAX_OUTPUT_TOKENS, DEFAULT_SIDE_QUESTION_MAX_QUESTION_CHARS,
    DefaultSideQuestionService, MAX_SIDE_QUESTION_MAX_OUTPUT_TOKENS,
    MAX_SIDE_QUESTION_MAX_QUESTION_CHARS, MIN_SIDE_QUESTION_MAX_OUTPUT_TOKENS,
    MIN_SIDE_QUESTION_MAX_QUESTION_CHARS, SideQuestionDeps, SideQuestionError, SideQuestionFuture,
    SideQuestionRequest, SideQuestionResult, SideQuestionService, SideQuestionSettings,
    SideQuestionSettingsError,
};
pub use skills::{
    FileSkillCatalog, SKILL_INDEX_HEADER, SkillCatalog, SkillDocument, SkillError,
    SkillIndexFragment, SkillMetadata, SkillRoot, SkillScope, SkillSettings, render_skill_index,
};
pub use subagent::{
    DEFAULT_SUBAGENT_MAX_CONCURRENT, DEFAULT_SUBAGENT_MAX_DEPTH, DEFAULT_SUBAGENT_MAX_MODEL_CALLS,
    DEFAULT_SUBAGENT_MAX_WAIT_MS, DEFAULT_SUBAGENT_TYPE, DefaultSubagentManager,
    MAX_RETAINED_SUBAGENTS_PER_PARENT, MAX_SUBAGENT_DESCRIPTION_CHARS, MAX_SUBAGENT_MAX_CONCURRENT,
    MAX_SUBAGENT_MAX_DEPTH, MAX_SUBAGENT_MAX_MODEL_CALLS, MAX_SUBAGENT_MAX_WAIT_MS,
    MIN_SUBAGENT_MAX_WAIT_MS, PROFILE_EXPLORE, PROFILE_PLAN, SUBAGENT_ISOLATION_NONE,
    SUBAGENT_ISOLATION_WORKTREE, SubagentError, SubagentFuture, SubagentIsolation, SubagentLaunch,
    SubagentManager, SubagentOutcome, SubagentProfile, SubagentProfileInfo, SubagentRegistry,
    SubagentRequest, SubagentResumeRequest, SubagentRuntime, SubagentSettings, SubagentSnapshot,
    SubagentStatus, SubagentWorktree, builtin_profiles,
};
pub use subagent::{ParentAwareSubagentModelResolver, SubagentModelResolver};
pub use tasks::{
    INITIAL_TASK_REVISION, TaskBindOutcome, TaskBindWorktreeRequest, TaskClaimOutcome,
    TaskClaimRequest, TaskDraft, TaskError, TaskItem, TaskOwner, TaskStatus, TaskStatusOutcome,
    TaskTransition, TaskUpdateRequest, ensure_dependencies_exist, validate_draft,
};
pub use team::{
    DEFAULT_TEAM_AUTO_CLAIM_TASKS, DEFAULT_TEAM_IDLE_POLL_MS, DEFAULT_TEAM_MAX_MEMBERS,
    DEFAULT_TEAM_MAX_MESSAGE_CHARS, DEFAULT_TEAM_MAX_MODEL_CALLS, DEFAULT_TEAM_PERMISSION_BUBBLING,
    DEFAULT_TEAM_PLAN_APPROVAL_TIMEOUT_MS, DEFAULT_TEAM_SHUTDOWN_GRACE_MS, DefaultTeamManager,
    MAX_TEAM_IDLE_POLL_MS, MAX_TEAM_INBOX_BATCH, MAX_TEAM_MAX_MEMBERS, MAX_TEAM_MAX_MESSAGE_CHARS,
    MAX_TEAM_MAX_MODEL_CALLS, MAX_TEAM_MEMBER_NAME_CHARS, MAX_TEAM_PLAN_APPROVAL_TIMEOUT_MS,
    MAX_TEAM_PROMPT_CHARS, MAX_TEAM_ROLE_CHARS, MAX_TEAM_SHUTDOWN_GRACE_MS, MIN_TEAM_IDLE_POLL_MS,
    MIN_TEAM_MAX_MESSAGE_CHARS, MIN_TEAM_PLAN_APPROVAL_TIMEOUT_MS, MIN_TEAM_SHUTDOWN_GRACE_MS,
    TEAM_BROADCAST_TARGET, TEAM_LEAD_ALIAS, TEAM_LEAD_NAME, Team, TeamDraft, TeamError, TeamFuture,
    TeamManager, TeamMember, TeamMemberDraft, TeamMemberInsert, TeamMemberStatus, TeamMembership,
    TeamMessage, TeamMessageDraft, TeamMessageKind, TeamMessagePriority, TeamPlanDecision,
    TeamPlanResolveRequest, TeamPlanSubmitRequest, TeamRequest, TeamRequestDraft,
    TeamRequestInsert, TeamRequestKind, TeamRequestResolution, TeamRequestStatus, TeamRoster,
    TeamRuntime, TeamSendReceipt, TeamSendRequest, TeamSettings, TeamShutdownOutcome,
    TeamShutdownRequest, TeamShutdownResponseRequest, TeamSpawnRequest, is_lead_target,
};
pub use telemetry::{
    ATTR_MODEL, ATTR_SESSION_ID, ATTR_TOOL, FinishedSpan, HistogramSample, InMemoryTelemetry,
    NoopTelemetry, OtelError, OtelGuard, OtelSettings, OtelSettingsError, OtelTelemetry,
    SpanAttributes, SpanHandle, SpanSpec, SpanStatus, TelemetrySetup, TelemetrySink,
    TelemetrySnapshot, build_telemetry, resolve_headers, validate_headers,
};
pub use terminal::{
    HostPlatform, MAX_TERMINAL_SHELL_PATH_CHARS, ResolvedShell, ShellFlavor, ShellResolver,
    SystemShellResolver, TerminalShell, TerminalShellError,
};
pub use todo::{
    DEFAULT_TODO_MAX_ACTIVE_FORM_CHARS, DEFAULT_TODO_MAX_CONTENT_CHARS, DEFAULT_TODO_MAX_ITEMS,
    InMemorySessionTodoRepository, MAX_TODO_MAX_ACTIVE_FORM_CHARS, MAX_TODO_MAX_CONTENT_CHARS,
    MAX_TODO_MAX_ITEMS, TodoSettings, render_todo_list,
};
pub use tool_executor::{
    DefaultToolExecutor, DefaultToolResultPolicy, ToolExecutionFuture, ToolExecutionRecord,
    ToolExecutionRequest, ToolExecutor, ToolExecutorDeps, ToolResultPolicy,
};
pub use tool_schema::{JsonSchemaValidator, ToolSchemaValidator};
pub use tools::{
    BackgroundWaitTool, BuiltinToolDeps, DirEntryInfo, InMemoryToolActivation,
    InMemoryToolRegistry, PathKind, PinnedTool, RegistryToolCatalog, SkillSearchTool,
    StdWorkspaceFs, StepToolCatalog, TaskDeleteTool, Tool, ToolActivation, ToolCapabilities,
    ToolCatalog, ToolCatalogEntry, ToolContext, ToolError, ToolExposure, ToolExposurePolicy,
    ToolFuture, ToolOutput, ToolRegistry, ToolSearchSettings, ToolSearchTool, ToolSource, ToolSpec,
    WorkspaceFs, register_mcp_resource_tools,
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
pub use workspace_roots::{
    MAX_ADDITIONAL_DIRS, WorkspaceDirError, canonicalize_existing_dir, normalize_additional_dirs,
};
pub use worktree::{
    CreateWorktreeRequest, DEFAULT_WORKTREE_BASE_REF, DEFAULT_WORKTREE_ENABLED,
    DefaultWorktreeManager, GitCliWorktree, GitWorktreeChangesRequest, GitWorktreeCreate,
    GitWorktreeCreated, GitWorktreeRemove, KeepWorktreeRequest, MAX_WORKTREE_NAME_CHARS,
    RemoveWorktreeRequest, WORKTREE_BRANCH_PREFIX, WORKTREE_STATE_DIR, WORKTREE_SUBDIR,
    WorktreeChanges, WorktreeError, WorktreeFuture, WorktreeGit, WorktreeManager, WorktreeRecord,
    WorktreeSaveOutcome, WorktreeSettings, WorktreeStatus, validate_worktree_name,
};
