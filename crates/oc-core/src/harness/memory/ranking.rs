//! 默认记忆排序：词面覆盖 × 重要性 × 时间衰减 × 使用频次，pinned 额外加权。
//!
//! 三因子加权对应 Generative Agents 的 retrieval（recency/importance/relevance）；
//! 先取候选再重排，对应 CrewAI 的「超额取样后复合打分」。

use super::entry::{MemoryEntry, MemoryHit};
use super::ports::{MemoryDecayPolicy, MemoryRanker};

const WEIGHT_RELEVANCE: f32 = 0.45;
const WEIGHT_SEMANTIC: f32 = 0.25;
const WEIGHT_IMPORTANCE: f32 = 0.10;
const WEIGHT_RECENCY: f32 = 0.10;
const WEIGHT_USAGE: f32 = 0.10;
const PINNED_BONUS: f32 = 1.0;
const IMPORTANCE_MIN: f32 = 1.0;
const IMPORTANCE_SPAN: f32 = 4.0;
const USAGE_SATURATION: f32 = 20.0;
const MILLIS_PER_DAY: f32 = 86_400_000.0;

/// 指数半衰期衰减策略。
#[derive(Debug, Clone, Copy)]
pub struct ExponentialMemoryDecay {
    half_life_days: f32,
}

impl ExponentialMemoryDecay {
    /// 以半衰期天数创建衰减策略。
    pub fn new(half_life_days: u32) -> Self {
        Self {
            half_life_days: half_life_days.max(1) as f32,
        }
    }
}

impl MemoryDecayPolicy for ExponentialMemoryDecay {
    fn factor(&self, age_ms: u64) -> f32 {
        let age_days = age_ms as f32 / MILLIS_PER_DAY;
        // 0.5^(age / half_life)
        (0.5_f32).powf(age_days / self.half_life_days)
    }
}

/// 默认加权排序器。
pub struct DefaultMemoryRanker<D: MemoryDecayPolicy> {
    decay: D,
}

impl<D: MemoryDecayPolicy> DefaultMemoryRanker<D> {
    /// 使用给定衰减策略创建排序器。
    pub fn new(decay: D) -> Self {
        Self { decay }
    }
}

impl<D: MemoryDecayPolicy> MemoryRanker for DefaultMemoryRanker<D> {
    fn rank(&self, candidates: Vec<MemoryEntry>, terms: &[String], now_ms: u64) -> Vec<MemoryHit> {
        let mut hits: Vec<MemoryHit> = candidates
            .into_iter()
            .map(|entry| {
                let score = self.score(&entry, terms, now_ms);
                MemoryHit { entry, score }
            })
            .collect();
        hits.sort_by(|left, right| {
            right
                .score
                .partial_cmp(&left.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| left.entry.id.cmp(&right.entry.id))
        });
        hits
    }
}

impl<D: MemoryDecayPolicy> DefaultMemoryRanker<D> {
    fn score(&self, entry: &MemoryEntry, terms: &[String], now_ms: u64) -> f32 {
        let relevance = relevance(entry, terms);
        let importance = (f32::from(entry.importance) - IMPORTANCE_MIN) / IMPORTANCE_SPAN;
        let importance = importance.clamp(0.0, 1.0);
        let age_ms = now_ms.saturating_sub(entry.updated_at_ms);
        let recency = self.decay.factor(age_ms).clamp(0.0, 1.0);
        let usage = (entry.use_count as f32 + 1.0).ln() / (USAGE_SATURATION + 1.0).ln();
        let semantic = entry
            .semantic_score_permille
            .map_or(0.0, |score| f32::from(score) / 1_000.0)
            .clamp(0.0, 1.0);
        let base = WEIGHT_RELEVANCE * relevance
            + WEIGHT_SEMANTIC * semantic
            + WEIGHT_IMPORTANCE * importance
            + WEIGHT_RECENCY * recency
            + WEIGHT_USAGE * usage.clamp(0.0, 1.0);
        if entry.pinned {
            base + PINNED_BONUS
        } else {
            base
        }
    }
}

fn relevance(entry: &MemoryEntry, terms: &[String]) -> f32 {
    if terms.is_empty() {
        return 0.0;
    }
    let content = entry.content.to_lowercase();
    let matched = terms
        .iter()
        .filter(|term| !term.is_empty() && content.contains(term.as_str()))
        .count();
    matched as f32 / terms.len() as f32
}
