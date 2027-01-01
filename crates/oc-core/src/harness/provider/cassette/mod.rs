//! Provider 级 cassette 录制、回放与存储端口。
//!
//! Cassette 记录规范化 [`ChatRequest`] 与 [`ProviderEvent`] 流，而不是
//! HTTP Header/原始响应，因此不会持久化 API Key 或认证头。回放默认
//! 按顺序精确匹配请求，并可校验全部交互是否消费完毕。

mod canonical;
mod error;
mod provider;
mod store;
mod types;

pub use canonical::{
    CassetteRequestCanonicalizer, DATE_PLACEHOLDER, IdentityCanonicalizer, PLATFORM_PLACEHOLDER,
    PathSubstitutionCanonicalizer, SHELL_PLACEHOLDER, WORKSPACE_PLACEHOLDER,
};
pub use error::CassetteError;
pub use provider::CassetteProvider;
pub use store::{CassetteFuture, CassetteStore, FileCassetteStore, InMemoryCassetteStore};
pub use types::{CASSETTE_VERSION, Cassette, CassetteId, CassetteInteraction, CassetteOutcome};
