//! Web 搜索 provider 标识、默认端点与能力元数据。

use std::fmt;

use serde::{Deserialize, Serialize};

/// 单次 Web 搜索允许的最大结果数。
pub const MAX_WEB_SEARCH_RESULTS: usize = 20;

/// DuckDuckGo HTML 搜索默认端点。
pub const DUCKDUCKGO_SEARCH_ENDPOINT: &str = "https://html.duckduckgo.com/html/";
/// Brave Search API 默认端点。
pub const BRAVE_SEARCH_ENDPOINT: &str = "https://api.search.brave.com/res/v1/web/search";
/// Tavily Search API 默认端点。
pub const TAVILY_SEARCH_ENDPOINT: &str = "https://api.tavily.com/search";
/// Exa Search API 默认端点。
pub const EXA_SEARCH_ENDPOINT: &str = "https://api.exa.ai/search";
/// Firecrawl Search API 默认端点。
pub const FIRECRAWL_SEARCH_ENDPOINT: &str = "https://api.firecrawl.dev/v2/search";
/// Perplexity Search API 默认端点。
pub const PERPLEXITY_SEARCH_ENDPOINT: &str = "https://api.perplexity.ai/search";

/// 内置 Web 搜索 provider 的稳定标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WebSearchProviderId {
    /// DuckDuckGo HTML/Lite，免 API Key。
    DuckDuckGo,
    /// Brave Search API。
    Brave,
    /// Tavily Search API。
    Tavily,
    /// Exa Search API。
    Exa,
    /// Firecrawl Search API。
    Firecrawl,
    /// Perplexity Search API。
    Perplexity,
}

impl WebSearchProviderId {
    /// 全部内置 provider，顺序即设置页默认展示顺序。
    pub const ALL: [Self; 6] = [
        Self::DuckDuckGo,
        Self::Brave,
        Self::Tavily,
        Self::Exa,
        Self::Firecrawl,
        Self::Perplexity,
    ];

    /// 配置与协议中使用的稳定字符串。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DuckDuckGo => "duckduckgo",
            Self::Brave => "brave",
            Self::Tavily => "tavily",
            Self::Exa => "exa",
            Self::Firecrawl => "firecrawl",
            Self::Perplexity => "perplexity",
        }
    }

    /// 面向设置页与错误信息的展示名称。
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::DuckDuckGo => "DuckDuckGo",
            Self::Brave => "Brave Search",
            Self::Tavily => "Tavily",
            Self::Exa => "Exa",
            Self::Firecrawl => "Firecrawl",
            Self::Perplexity => "Perplexity",
        }
    }

    /// 是否必须配置 API Key 凭据引用。
    pub const fn requires_credential(self) -> bool {
        self.credential_env().is_some()
    }

    /// 对应的默认环境变量名；免密钥 provider 返回 `None`。
    pub const fn credential_env(self) -> Option<&'static str> {
        match self {
            Self::DuckDuckGo => None,
            Self::Brave => Some("BRAVE_API_KEY"),
            Self::Tavily => Some("TAVILY_API_KEY"),
            Self::Exa => Some("EXA_API_KEY"),
            Self::Firecrawl => Some("FIRECRAWL_API_KEY"),
            Self::Perplexity => Some("PERPLEXITY_API_KEY"),
        }
    }

    /// 该 provider 的默认端点 URL。
    pub const fn default_endpoint(self) -> &'static str {
        match self {
            Self::DuckDuckGo => DUCKDUCKGO_SEARCH_ENDPOINT,
            Self::Brave => BRAVE_SEARCH_ENDPOINT,
            Self::Tavily => TAVILY_SEARCH_ENDPOINT,
            Self::Exa => EXA_SEARCH_ENDPOINT,
            Self::Firecrawl => FIRECRAWL_SEARCH_ENDPOINT,
            Self::Perplexity => PERPLEXITY_SEARCH_ENDPOINT,
        }
    }

    /// 解析配置/请求中的 provider 标识；`ddg` 作为 DuckDuckGo 兼容别名。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "duckduckgo" | "ddg" => Some(Self::DuckDuckGo),
            "brave" => Some(Self::Brave),
            "tavily" => Some(Self::Tavily),
            "exa" => Some(Self::Exa),
            "firecrawl" => Some(Self::Firecrawl),
            "perplexity" => Some(Self::Perplexity),
            _ => None,
        }
    }
}

impl fmt::Display for WebSearchProviderId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}
