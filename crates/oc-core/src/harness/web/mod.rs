//! Web 访问组件：HTTP 抓取端口、可插拔搜索 provider、路由后端、SSRF 安全解析与配置模型。
//!
//! 工具层只负责参数校验与模型可读展示；HTTP、HTML→Markdown、DNS 安全解析与
//! 搜索 API 协议均由成熟组件或独立适配器承担，输出继续进入统一 `ToolExecutor`
//! 的策略、审批、截断与 Spill 管线。

mod body;
mod fetcher;
mod html;
mod ports;
mod search;
mod security;
mod settings;
mod types;

pub use fetcher::ReqwestWebFetcher;
pub use ports::{WebFetcher, WebSearchBackend};
pub use search::{
    BRAVE_SEARCH_ENDPOINT, BraveSearchProvider, CompositeWebSearchBackend,
    DUCKDUCKGO_SEARCH_ENDPOINT, DuckDuckGoSearchProvider, EXA_SEARCH_ENDPOINT, ExaSearchProvider,
    FIRECRAWL_SEARCH_ENDPOINT, FirecrawlSearchProvider, MAX_WEB_SEARCH_RESULTS,
    PERPLEXITY_SEARCH_ENDPOINT, PerplexitySearchProvider, TAVILY_SEARCH_ENDPOINT,
    TavilySearchProvider, WebSearchProvider, WebSearchProviderId, WebSearchProviderInfo,
};
pub use security::{MAX_URL_LENGTH, is_public_ip, validate_public_url};
pub use settings::{
    DEFAULT_WEB_SEARCH_MAX_RESULTS, DEFAULT_WEB_SEARCH_PROVIDER, DEFAULT_WEB_SEARCH_TIMEOUT_MS,
    WebSearchAutoSettings, WebSearchProviderSettings, WebSearchSelection, WebSearchSettings,
    WebSearchSettingsError,
};
pub use types::{
    WebFetchError, WebFetchRequest, WebFetchResponse, WebFuture, WebSearchAutoRequest,
    WebSearchAutoStrategy, WebSearchError, WebSearchRequest, WebSearchResponse, WebSearchResult,
    WebSearchTarget,
};
