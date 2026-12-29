//! 记忆语义检索适配层：Embedding 端口、OpenAI 兼容实现与混合检索器。

mod hybrid;
mod openai;
mod port;

pub use hybrid::HybridMemoryRetriever;
pub use openai::ConfigOpenAiEmbeddingProvider;
pub use port::EmbeddingProvider;
