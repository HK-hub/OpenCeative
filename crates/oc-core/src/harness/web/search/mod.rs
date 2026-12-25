//! 多引擎 Web 搜索：provider 接口、内置适配器与组合路由。

mod brave;
mod common;
mod duckduckgo;
mod exa;
mod firecrawl;
mod http;
mod ids;
mod perplexity;
mod provider;
mod router;
mod tavily;

pub use brave::BraveSearchProvider;
pub use duckduckgo::DuckDuckGoSearchProvider;
pub use exa::ExaSearchProvider;
pub use firecrawl::FirecrawlSearchProvider;
pub use ids::{
    BRAVE_SEARCH_ENDPOINT, DUCKDUCKGO_SEARCH_ENDPOINT, EXA_SEARCH_ENDPOINT,
    FIRECRAWL_SEARCH_ENDPOINT, MAX_WEB_SEARCH_RESULTS, PERPLEXITY_SEARCH_ENDPOINT,
    TAVILY_SEARCH_ENDPOINT, WebSearchProviderId,
};
pub use perplexity::PerplexitySearchProvider;
pub use provider::{WebSearchProvider, WebSearchProviderInfo};
pub use router::CompositeWebSearchBackend;
pub use tavily::TavilySearchProvider;
