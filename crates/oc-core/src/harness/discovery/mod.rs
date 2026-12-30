//! 工具与技能发现共用的文本检索基础设施。
//!
//! - `ports`：排序端口与文档/命中值对象；
//! - `tokenizer`：中英文混合分词适配器（实现 `bm25::Tokenizer`）；
//! - `bm25`：复用 `bm25` crate 的 BM25 打分与排序实现。
//!
//! 本模块不包含业务语义，只提供确定性、无 IO、可并发调用的排序能力，
//! 供 `tool_search` 与 `skill_search` 等发现工具共享。

mod bm25;
mod ports;
mod tokenizer;

pub use bm25::Bm25TextRanker;
pub use ports::{SearchDocument, SearchHit, TextRanker};
pub use tokenizer::DiscoveryTokenizer;
