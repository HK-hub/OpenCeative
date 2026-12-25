//! 工作区内容/文件搜索端口与基于 ripgrep 引擎的默认实现。
//!
//! 遍历、`.gitignore`/`.ignore`/`.rgignore` 处理、二进制检测、逐行正则匹配与
//! 上下文收集全部复用 ripgrep 官方 crate（`ignore`、`grep-searcher`、`grep-regex`）；
//! 本模块只负责参数映射、路径归一化、输出限额、取消传播、稳定排序与端口抽象。

mod glob;
mod grep;
mod ripgrep;
mod types;
mod walker;

pub use ripgrep::RipgrepSearch;
pub use types::{
    GlobRequest, GlobResult, GrepLine, GrepRequest, GrepResult, SearchBackend, SearchError,
    SearchFuture,
};
