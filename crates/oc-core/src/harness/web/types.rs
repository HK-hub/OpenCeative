//! Web 抓取与搜索的请求、响应与错误类型。

use std::fmt;
use std::future::Future;
use std::pin::Pin;

use serde::{Deserialize, Serialize};

/// Web 异步调用返回类型。
pub type WebFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 一次网页抓取请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebFetchRequest {
    /// 目标 URL。
    pub url: String,
    /// 响应体最大字节数。
    pub max_bytes: usize,
    /// 输出 Markdown/文本最大字符数。
    pub max_chars: usize,
    /// 总超时毫秒数。
    pub timeout_ms: u64,
    /// 最大重定向次数。
    pub max_redirects: u32,
    /// 请求 User-Agent。
    pub user_agent: String,
}

/// 一次网页抓取结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebFetchResponse {
    /// 跟随安全重定向后的最终 URL。
    pub final_url: String,
    /// HTTP 状态码。
    pub status: u16,
    /// 响应 Content-Type。
    pub content_type: Option<String>,
    /// 转换后的文本/Markdown 内容。
    pub body: String,
    /// 读取的原始响应字节数。
    pub bytes: usize,
    /// 是否因字符上限被截断。
    pub truncated: bool,
}

/// 网页抓取错误分类。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WebFetchError {
    /// URL 格式非法。
    #[error("URL 无效：{0}")]
    InvalidUrl(String),
    /// 仅允许 http/https。
    #[error("不支持的 URL 协议：{0}")]
    UnsupportedScheme(String),
    /// URL 超过安全长度上限。
    #[error("URL 超过最大长度 {0} 字符")]
    UrlTooLong(usize),
    /// 主机名属于内部地址。
    #[error("禁止访问内部主机：{0}")]
    BlockedHost(String),
    /// 解析地址或目标 IP 属于私有/保留网段。
    #[error("禁止访问私有或保留地址：{0}")]
    BlockedAddress(String),
    /// 客户端初始化失败。
    #[error("HTTP 客户端初始化失败：{0}")]
    Client(String),
    /// 传输层失败。
    #[error("HTTP 抓取失败：{0}")]
    Request(String),
    /// 抓取超时。
    #[error("网页抓取超时")]
    Timeout,
    /// 调用被取消。
    #[error("网页抓取已取消")]
    Cancelled,
    /// 响应体超过字节上限。
    #[error("响应体超过最大字节上限 {limit}")]
    TooLarge {
        /// 字节上限。
        limit: usize,
    },
    /// 响应内容类型不支持文本展示。
    #[error("不支持的响应内容类型：{0}")]
    UnsupportedContentType(String),
    /// 重定向被安全策略阻止。
    #[error("重定向被阻止：{0}")]
    RedirectBlocked(String),
    /// HTML 转换失败。
    #[error("HTML 转 Markdown 失败：{0}")]
    Conversion(String),
}

/// auto 模式的候选选择策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebSearchAutoStrategy {
    /// 按配置顺序依次尝试，失败自动切换下一个（顺序重试/降级）。
    Ordered,
    /// 每次从轮询游标开始，失败后循环尝试其余候选。
    RoundRobin,
    /// 每次随机选择起点，失败后循环尝试其余候选。
    Random,
}

impl WebSearchAutoStrategy {
    /// 配置与协议中使用的稳定字符串。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ordered => "ordered",
            Self::RoundRobin => "round_robin",
            Self::Random => "random",
        }
    }

    /// 解析配置中的策略字符串。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "ordered" => Some(Self::Ordered),
            "round_robin" | "round-robin" | "roundrobin" => Some(Self::RoundRobin),
            "random" => Some(Self::Random),
            _ => None,
        }
    }
}

impl fmt::Display for WebSearchAutoStrategy {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// auto 模式下单个候选 provider 的调用目标。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebSearchTarget {
    /// provider 标识字符串。
    pub provider: String,
    /// 搜索 API 端点。
    pub endpoint: String,
    /// API Key 凭据引用。
    pub credential_ref: Option<String>,
}

/// auto 模式请求参数：候选目标与选择策略。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebSearchAutoRequest {
    /// 候选选择策略。
    pub strategy: WebSearchAutoStrategy,
    /// 按配置顺序排列的候选目标。
    pub targets: Vec<WebSearchTarget>,
    /// 单个 provider 失败后的冷却时间（毫秒）；0 表示关闭冷却。
    pub cooldown_ms: u64,
    /// 同一 provider 内的额外重试次数（不影响 fallback 到下一个 provider）。
    pub max_retries: u32,
}

/// 一次 Web 搜索请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebSearchRequest {
    /// 搜索 provider 标识。
    pub provider: String,
    /// 查询文本。
    pub query: String,
    /// 期望返回条数。
    pub max_results: usize,
    /// 搜索 API 端点。
    pub endpoint: String,
    /// API Key 凭据引用。
    pub credential_ref: Option<String>,
    /// 总超时毫秒数。
    pub timeout_ms: u64,
    /// 请求使用的 User-Agent（DuckDuckGo 等 HTML 接口需要）。
    pub user_agent: String,
    /// 仅当 `provider == "auto"` 时存在的候选策略与目标。
    pub auto: Option<WebSearchAutoRequest>,
}

/// 单条 Web 搜索结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebSearchResult {
    /// 结果标题。
    pub title: String,
    /// 结果 URL。
    pub url: String,
    /// 摘要文本。
    pub description: String,
    /// 可选的来源主机名。
    pub source: Option<String>,
}

/// 一次 Web 搜索响应。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebSearchResponse {
    /// 实际使用的 provider。
    pub provider: String,
    /// 原始查询。
    pub query: String,
    /// 搜索结果列表。
    pub results: Vec<WebSearchResult>,
    /// 是否因结果数上限截断。
    pub truncated: bool,
}

/// Web 搜索错误分类。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WebSearchError {
    /// 不支持的 provider。
    #[error("不支持的搜索 provider：{0}")]
    UnsupportedProvider(String),
    /// 查询为空或结果数非法。
    #[error("搜索参数无效：{0}")]
    InvalidRequest(String),
    /// 搜索端点不安全或非法。
    #[error("搜索端点无效：{0}")]
    InvalidEndpoint(String),
    /// 未配置凭据引用。
    #[error("未配置搜索 API 凭据引用")]
    MissingCredential,
    /// 凭据解析失败。
    #[error("搜索凭据解析失败：{0}")]
    Credential(String),
    /// 客户端初始化失败。
    #[error("HTTP 客户端初始化失败：{0}")]
    Client(String),
    /// 传输层失败。
    #[error("搜索请求失败：{0}")]
    Request(String),
    /// 搜索超时。
    #[error("搜索请求超时")]
    Timeout,
    /// 搜索被取消。
    #[error("搜索已取消")]
    Cancelled,
    /// 认证失败。
    #[error("搜索认证失败：{0}")]
    Auth(String),
    /// 触发限流。
    #[error("搜索请求被限流")]
    RateLimited {
        /// 可选重试等待时间（毫秒）。
        retry_after_ms: Option<u64>,
    },
    /// 非成功 HTTP 状态。
    #[error("搜索返回 HTTP {status}：{message}")]
    HttpStatus {
        /// HTTP 状态码。
        status: u16,
        /// 截断后的错误消息。
        message: String,
    },
    /// 响应解析失败。
    #[error("搜索响应解析失败：{0}")]
    Protocol(String),
    /// 响应体超过上限。
    #[error("搜索响应超过最大字节上限 {limit}")]
    TooLarge {
        /// 字节上限。
        limit: usize,
    },
    /// 注册了重复的 provider 标识。
    #[error("搜索 provider 重复注册：{0}")]
    DuplicateProvider(String),
    /// auto 模式下没有任何具备凭据且已注册的可用 provider。
    #[error("没有可用的搜索 provider，请检查 auto.order 与各 provider 凭据配置")]
    NoAvailableProvider,
    /// auto 模式下所有候选 provider 均失败。
    #[error("所有搜索 provider 均失败：{details}")]
    AllProvidersFailed {
        /// 每个候选 provider 的错误摘要。
        details: String,
    },
}
