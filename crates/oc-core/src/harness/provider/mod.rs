//! Provider 端口、统一事件流、模型目录与多协议适配器。
//!
//! 领域层只依赖 [`ChatProvider`]、[`ProviderEvent`] 与协议无关的请求/响应
//! 类型；wire protocol、HTTP 传输、SSE 解析与重试策略都在适配器层。
//! 首批协议：`openai_chat`、`openai_responses`、`anthropic_messages`。

mod anthropic;
mod cassette;
mod catalog;
mod config;
mod error;
mod metering;
mod mock;
mod openai_chat;
mod openai_responses;
mod registry;
mod resilience;
mod retry;
pub(crate) mod sse;
mod token_count;
mod trait_def;
pub(crate) mod transport;
mod types;

pub use anthropic::{AnthropicConfig, AnthropicMessagesProvider};
pub use cassette::{
    CASSETTE_VERSION, Cassette, CassetteError, CassetteFuture, CassetteId, CassetteInteraction,
    CassetteOutcome, CassetteProvider, CassetteRequestCanonicalizer, CassetteStore,
    DATE_PLACEHOLDER, FileCassetteStore, IdentityCanonicalizer, InMemoryCassetteStore,
    PLATFORM_PLACEHOLDER, PathSubstitutionCanonicalizer, SHELL_PLACEHOLDER, WORKSPACE_PLACEHOLDER,
};
pub use catalog::{
    CatalogError, ModelCapabilities, ModelCatalog, ModelDescriptor, StaticModelCatalog,
    default_capabilities,
};
pub use config::{DEFAULT_PROVIDER_MAX_TOKENS, ProviderConfig, ProviderProtocol};
pub use error::{ProviderError, ProviderErrorKind};
pub use metering::{PromptCachePlan, TokenCount, TokenCountSource};
pub use mock::MockProvider;
pub use openai_chat::{OpenAiChatConfig, OpenAiChatProvider};
pub use openai_responses::{OpenAiResponsesConfig, OpenAiResponsesProvider};
pub use registry::{ProviderFactory, ProviderRegistry, UnconfiguredProvider};
pub use resilience::{
    AtomicCircuitBreaker, CatalogCostCalculator, CircuitBreaker, CircuitBreakerSettings,
    CircuitBreakerState, CircuitBreakingProvider, CircuitKey, CircuitOutcome, CircuitPermit,
    CircuitSnapshot, CostCalculator, CostError, CostEstimate, CostFuture, CostLedger,
    CostRecordRequest, CostRecorder, CostSource, CostSummary, GovernorRateLimiter,
    InMemoryCostLedger, ModelCostSummary, NoopCircuitBreaker, NoopRateLimiter, ProviderIdentity,
    ProviderResilienceSettings, ProviderResilienceSettingsError, RateLimitDimension, RateLimitKey,
    RateLimitSettings, RateLimitedProvider, RateLimiter, RepositoryCostLedger, RetrySettings,
    aggregate_records, build_persistent_cost_recorder, build_rate_limiter,
    build_resilient_provider, rate_limit_keys,
};
pub use retry::{ExponentialBackoffRetry, RetryPolicy, RetryingProvider};
pub use token_count::TiktokenEncoding;
pub use trait_def::{ChatProvider, collect_response};
pub use transport::{
    ByteStream, HttpTransport, ReqwestTransport, TransportError, TransportRequest,
    TransportResponse,
};
pub use types::{
    ChatContentPart, ChatMessage, ChatRequest, ChatResponse, ChatRole, ImageDetail, ProviderEvent,
    ProviderFuture, ProviderStream, ProviderToolCall, ReasoningBlock, ReasoningKind,
    StructuredOutputSpec, TokenUsage, ToolDefinition,
};
