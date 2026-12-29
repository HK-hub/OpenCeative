//! 记忆子系统：领域值对象、端口、写入门禁、排序、渲染与上下文片段。
//!
//! 记忆与压缩互补：压缩收敛会话内历史，记忆承载跨会话事实。
//! 所有实现都通过本模块导出的 trait 注入，默认实现为 SQLite 存储，
//! 可替换为文件、全文索引或向量库。

mod embedding;
mod entry;
mod error;
mod extract;
mod fragment;
mod ports;
mod query;
mod ranking;
mod redactor;
mod render;
mod settings;
mod types;

pub use embedding::{ConfigOpenAiEmbeddingProvider, EmbeddingProvider, HybridMemoryRetriever};
pub use entry::{MemoryDraft, MemoryEntry, MemoryFilter, MemoryHit, MemoryQuery, MemorySnippet};
pub use error::MemoryError;
pub use extract::{
    MemoryExtractionInput, MemoryExtractionOutcome, MemoryExtractor, ProviderMemoryExtractor,
};
pub use fragment::MemoryFragment;
pub use ports::{
    MemoryDecayPolicy, MemoryFuture, MemoryRanker, MemoryRetriever, MemoryStore, MemoryWritePolicy,
};
pub use query::{MAX_QUERY_TERMS, USER_SCOPE_ID, is_cjk, query_terms, recall_scopes};
pub use ranking::{DefaultMemoryRanker, ExponentialMemoryDecay};
pub use redactor::{
    MAX_IMPORTANCE, MIN_IMPORTANCE, REDACTION_MARK, SecretMemoryPolicy, redact_secrets,
};
pub use render::{MEMORY_HEADER, render_memory, to_snippets, within_token_budget};
pub use settings::{
    DEFAULT_MEMORY_AUTO_EXTRACT_MAX_ITEMS, DEFAULT_MEMORY_DECAY_HALF_LIFE_DAYS,
    DEFAULT_MEMORY_MAX_CONTENT_CHARS, DEFAULT_MEMORY_RECALL_MAX_TOKENS,
    DEFAULT_MEMORY_RECALL_TOP_K, MAX_MEMORY_CONTENT_CHARS, MAX_MEMORY_RECALL_TOP_K, MemorySettings,
};
pub use types::{MemoryKind, MemoryScope, MemorySource, MemoryTrust};
