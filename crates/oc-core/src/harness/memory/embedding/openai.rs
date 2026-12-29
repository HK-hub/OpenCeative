//! 配置驱动的 OpenAI 兼容 `/embeddings` 适配器。

use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::json;

use crate::config_system::{
    ConfigError, ConfigResolver, EffectiveScope, KEY_MEMORY_EMBEDDINGS_API_KEY,
    KEY_MEMORY_EMBEDDINGS_BASE_URL, KEY_MEMORY_EMBEDDINGS_BATCH_SIZE, KEY_MEMORY_EMBEDDINGS_MODEL,
    KEY_MEMORY_EMBEDDINGS_TIMEOUT_MS, KEY_MEMORY_SEMANTIC_ENABLED,
};
use crate::harness::credentials::{CredentialProvider, ExposeSecret};
use crate::harness::memory::{MemoryError, MemoryFuture};
use crate::harness::provider::transport::join_url;

use super::port::EmbeddingProvider;

const EMBEDDINGS_PATH: &str = "/embeddings";
const DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";
const DEFAULT_MODEL: &str = "text-embedding-3-small";
const DEFAULT_TIMEOUT_MS: u64 = 15_000;
const DEFAULT_BATCH_SIZE: usize = 64;
const MAX_INPUT_CHARS: usize = 8_000;
const ERROR_BODY_LIMIT: usize = 300;

/// 从配置中心与凭据提供者动态解析参数的 Embedding 实现。
pub struct ConfigOpenAiEmbeddingProvider {
    resolver: Arc<dyn ConfigResolver>,
    credentials: Arc<dyn CredentialProvider>,
    client: reqwest::Client,
}

impl ConfigOpenAiEmbeddingProvider {
    /// 创建适配器。
    pub fn new(
        resolver: Arc<dyn ConfigResolver>,
        credentials: Arc<dyn CredentialProvider>,
    ) -> Self {
        Self {
            resolver,
            credentials,
            client: reqwest::Client::new(),
        }
    }

    async fn config<T: serde::de::DeserializeOwned>(
        &self,
        key: &str,
        default: T,
    ) -> Result<T, MemoryError> {
        let resolved = self
            .resolver
            .resolve(key, &EffectiveScope::default())
            .await
            .map_err(|error| MemoryError::Embedding(format!("读取 {key} 失败：{error}")))?;
        if resolved.source_scope_type.is_none() && resolved.value.is_null() {
            return Ok(default);
        }
        serde_json::from_value(resolved.value)
            .map_err(|error| MemoryError::Embedding(format!("解析 {key} 失败：{error}")))
    }

    async fn resolve_api_key(&self) -> Result<String, MemoryError> {
        let reference: String = self
            .config(KEY_MEMORY_EMBEDDINGS_API_KEY, String::new())
            .await?;
        if reference.trim().is_empty() {
            return Err(MemoryError::Embedding(
                "未配置 Embedding API Key 凭据引用".to_owned(),
            ));
        }
        let secret = self
            .credentials
            .resolve(reference.trim())
            .map_err(|error| MemoryError::Embedding(format!("解析 Embedding 凭据失败：{error}")))?;
        Ok(secret.expose_secret().to_owned())
    }

    async fn embed_batch(
        &self,
        endpoint: &str,
        api_key: &str,
        model: &str,
        timeout_ms: u64,
        texts: &[String],
    ) -> Result<Vec<Vec<f32>>, MemoryError> {
        let response = self
            .client
            .post(endpoint)
            .bearer_auth(api_key)
            .timeout(Duration::from_millis(timeout_ms))
            .json(&json!({"model": model, "input": texts}))
            .send()
            .await
            .map_err(|error| MemoryError::Embedding(format!("Embedding 请求失败：{error}")))?;
        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            let preview: String = body.chars().take(ERROR_BODY_LIMIT).collect();
            return Err(MemoryError::Embedding(format!(
                "Embedding 端点返回 {status}：{preview}"
            )));
        }
        let parsed: EmbeddingResponse = response
            .json()
            .await
            .map_err(|error| MemoryError::Embedding(format!("Embedding 响应解析失败：{error}")))?;
        let mut data = parsed.data;
        data.sort_by_key(|item| item.index.unwrap_or(0));
        if data.len() != texts.len() {
            return Err(MemoryError::Embedding(format!(
                "Embedding 返回数量 {} 与输入 {} 不一致",
                data.len(),
                texts.len()
            )));
        }
        let mut vectors = Vec::with_capacity(data.len());
        for item in data {
            if item.embedding.is_empty() || item.embedding.iter().any(|value| !value.is_finite()) {
                return Err(MemoryError::Embedding(
                    "Embedding 返回了空向量或非有限数值".to_owned(),
                ));
            }
            vectors.push(item.embedding);
        }
        Ok(vectors)
    }
}

impl EmbeddingProvider for ConfigOpenAiEmbeddingProvider {
    fn embed(&self, texts: Vec<String>) -> MemoryFuture<'_, Result<Vec<Vec<f32>>, MemoryError>> {
        Box::pin(async move {
            let enabled: bool = self.config(KEY_MEMORY_SEMANTIC_ENABLED, false).await?;
            if !enabled {
                return Err(MemoryError::Embedding("语义检索未启用".to_owned()));
            }
            let api_key = self.resolve_api_key().await?;
            let base_url: String = self
                .config(KEY_MEMORY_EMBEDDINGS_BASE_URL, DEFAULT_BASE_URL.to_owned())
                .await?;
            let model: String = self
                .config(KEY_MEMORY_EMBEDDINGS_MODEL, DEFAULT_MODEL.to_owned())
                .await?;
            let timeout_ms: u64 = self
                .config(KEY_MEMORY_EMBEDDINGS_TIMEOUT_MS, DEFAULT_TIMEOUT_MS)
                .await?;
            let batch_size: usize = self
                .config(KEY_MEMORY_EMBEDDINGS_BATCH_SIZE, DEFAULT_BATCH_SIZE)
                .await?
                .max(1);
            if base_url.trim().is_empty() || model.trim().is_empty() || timeout_ms == 0 {
                return Err(MemoryError::Embedding("Embedding 配置无效".to_owned()));
            }
            let endpoint = join_url(base_url.trim(), EMBEDDINGS_PATH);
            let bounded: Vec<String> = texts
                .into_iter()
                .map(|text| truncate_chars(&text, MAX_INPUT_CHARS))
                .collect();
            let mut vectors = Vec::with_capacity(bounded.len());
            for batch in bounded.chunks(batch_size) {
                let mut part = self
                    .embed_batch(&endpoint, &api_key, model.trim(), timeout_ms, batch)
                    .await?;
                vectors.append(&mut part);
            }
            Ok(vectors)
        })
    }
}

#[derive(Debug, Deserialize)]
struct EmbeddingResponse {
    data: Vec<EmbeddingDatum>,
}

#[derive(Debug, Deserialize)]
struct EmbeddingDatum {
    embedding: Vec<f32>,
    #[serde(default)]
    index: Option<usize>,
}

fn truncate_chars(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    text.chars().take(limit).collect()
}

impl From<ConfigError> for MemoryError {
    fn from(error: ConfigError) -> Self {
        MemoryError::Embedding(error.to_string())
    }
}
