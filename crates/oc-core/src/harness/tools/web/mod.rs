//! Web 工具类别：`web_fetch` / `web_search`，共享抓取与搜索端口。

mod fetch;
mod search;

pub use fetch::WebFetchTool;
pub use search::WebSearchTool;
