//! Web 访问组件：HTTP 抓取端口、搜索后端端口、SSRF 安全解析与默认适配器。
//!
//! 工具层只负责参数校验与模型可读展示；HTTP、HTML→Markdown、DNS 安全解析与
//! 搜索 API 协议均由成熟组件或独立适配器承担，输出继续进入统一 `ToolExecutor`
//! 的策略、审批、截断与 Spill 管线。

mod body;
mod brave;
mod fetcher;
mod html;
mod ports;
mod security;
mod types;

pub use brave::BraveWebSearchBackend;
pub use fetcher::ReqwestWebFetcher;
pub use ports::{WebFetcher, WebSearchBackend};
pub use security::{MAX_URL_LENGTH, is_public_ip, validate_public_url};
pub use types::{
    WebFetchError, WebFetchRequest, WebFetchResponse, WebFuture, WebSearchError, WebSearchRequest,
    WebSearchResponse, WebSearchResult,
};
