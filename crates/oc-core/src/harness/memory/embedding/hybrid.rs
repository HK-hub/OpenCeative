//! 混合记忆检索：词面候选 ∪ 全量候选，叠加 Embedding 语义相似度。

use std::sync::Arc;

use crate::config_system::{ConfigResolver, EffectiveScope, KEY_MEMORY_SEMANTIC_CANDIDATE_LIMIT};
use crate::harness::memory::ports::{MemoryRetriever, MemoryStore};
use crate::harness::memory::{MemoryEntry, MemoryError, MemoryFilter, MemoryFuture, MemoryQuery};

use super::port::EmbeddingProvider;

const DEFAULT_CANDIDATE_LIMIT: usize = 200;
const MAX_CANDIDATE_LIMIT: usize = 2_000;
const MAX_EMBED_CHARS: usize = 4_000;
const MIN_SEMANTIC_SCORE_PERMILLE: u16 = 100;

/// 在词面检索基础上叠加语义相似度的检索器。
pub struct HybridMemoryRetriever {
    base: Arc<dyn MemoryRetriever>,
    store: Arc<dyn MemoryStore>,
    resolver: Arc<dyn ConfigResolver>,
    embedder: Arc<dyn EmbeddingProvider>,
}

impl HybridMemoryRetriever {
    /// 创建混合检索器；语义失败时自动回退词面候选。
    pub fn new(
        base: Arc<dyn MemoryRetriever>,
        store: Arc<dyn MemoryStore>,
        resolver: Arc<dyn ConfigResolver>,
        embedder: Arc<dyn EmbeddingProvider>,
    ) -> Self {
        Self {
            base,
            store,
            resolver,
            embedder,
        }
    }

    async fn semantic_enabled(&self) -> bool {
        resolve_bool(
            self.resolver.as_ref(),
            crate::config_system::KEY_MEMORY_SEMANTIC_ENABLED,
            false,
        )
        .await
    }

    async fn candidate_limit(&self) -> usize {
        self.resolver
            .resolve(
                KEY_MEMORY_SEMANTIC_CANDIDATE_LIMIT,
                &EffectiveScope::default(),
            )
            .await
            .ok()
            .and_then(|resolved| resolved.value.as_u64())
            .and_then(|value| usize::try_from(value).ok())
            .unwrap_or(DEFAULT_CANDIDATE_LIMIT)
            .clamp(1, MAX_CANDIDATE_LIMIT)
    }

    async fn semantic_candidates(&self, query: &MemoryQuery) -> Option<Vec<MemoryEntry>> {
        let limit = self.candidate_limit().await;
        let all = self
            .store
            .list(MemoryFilter {
                scopes: query.scopes.clone(),
                kinds: Vec::new(),
                limit: Some(limit),
            })
            .await
            .ok()?;
        if all.is_empty() {
            return Some(Vec::new());
        }
        let query_text = query.terms.join(" ");
        let mut inputs = Vec::with_capacity(all.len() + 1);
        inputs.push(truncate_chars(&query_text, MAX_EMBED_CHARS));
        inputs.extend(
            all.iter()
                .map(|entry| truncate_chars(&entry.content, MAX_EMBED_CHARS)),
        );
        let vectors = self.embedder.embed(inputs).await.ok()?;
        if vectors.len() != all.len() + 1 {
            return None;
        }
        let query_vector = &vectors[0];
        let mut scored = Vec::with_capacity(all.len());
        let mut max_score = 0_u16;
        for (mut entry, vector) in all.into_iter().zip(vectors.iter().skip(1)) {
            let score = cosine_score(query_vector, vector);
            max_score = max_score.max(score);
            entry.semantic_score_permille = Some(score);
            scored.push(entry);
        }
        if max_score < MIN_SEMANTIC_SCORE_PERMILLE {
            return Some(Vec::new());
        }
        Some(scored)
    }
}

impl MemoryRetriever for HybridMemoryRetriever {
    fn retrieve(
        &self,
        query: MemoryQuery,
    ) -> MemoryFuture<'_, Result<Vec<MemoryEntry>, MemoryError>> {
        Box::pin(async move {
            let lexical = self.base.retrieve(query.clone()).await?;
            if query.terms.is_empty() || !self.semantic_enabled().await {
                return Ok(lexical);
            }
            let Some(semantic) = self.semantic_candidates(&query).await else {
                return Ok(lexical);
            };
            if semantic.is_empty() {
                return Ok(lexical);
            }
            let mut merged = semantic;
            for entry in lexical {
                if merged.iter().any(|existing| existing.id == entry.id) {
                    continue;
                }
                merged.push(entry);
            }
            Ok(merged)
        })
    }
}

async fn resolve_bool(resolver: &dyn ConfigResolver, key: &str, default: bool) -> bool {
    resolver
        .resolve(key, &EffectiveScope::default())
        .await
        .ok()
        .and_then(|resolved| serde_json::from_value(resolved.value).ok())
        .unwrap_or(default)
}

fn cosine_score(left: &[f32], right: &[f32]) -> u16 {
    if left.len() != right.len() || left.is_empty() {
        return 0;
    }
    let mut dot = 0.0_f64;
    let mut left_norm = 0.0_f64;
    let mut right_norm = 0.0_f64;
    for (a, b) in left.iter().zip(right.iter()) {
        let a = f64::from(*a);
        let b = f64::from(*b);
        dot += a * b;
        left_norm += a * a;
        right_norm += b * b;
    }
    if left_norm <= f64::EPSILON || right_norm <= f64::EPSILON {
        return 0;
    }
    let similarity = (dot / (left_norm.sqrt() * right_norm.sqrt())).clamp(0.0, 1.0);
    (similarity * 1_000.0).round() as u16
}

fn truncate_chars(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    text.chars().take(limit).collect()
}
