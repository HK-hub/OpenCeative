//! 成本账本端口与进程内累计实现。

use std::collections::BTreeMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use super::calculator::{CostEstimate, CostSource};

/// 单个模型的累计成本明细。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ModelCostSummary {
    /// 模型标识。
    pub model: String,
    /// 调用次数。
    pub requests: u64,
    /// 累计输入 token。
    pub input_tokens: u64,
    /// 累计输出 token。
    pub output_tokens: u64,
    /// 累计估算成本（微美元）。
    pub total_cost_micros: u64,
}

/// 成本账本汇总。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CostSummary {
    /// 累计调用次数。
    pub requests: u64,
    /// 累计输入 token。
    pub input_tokens: u64,
    /// 累计输出 token。
    pub output_tokens: u64,
    /// 累计估算成本（微美元）。
    pub total_cost_micros: u64,
    /// 使用目录定价的调用次数。
    pub catalog_priced_requests: u64,
    /// 未命中目录定价的调用次数。
    pub unknown_pricing_requests: u64,
    /// 按模型分组的明细。
    pub by_model: BTreeMap<String, ModelCostSummary>,
}

/// 成本账本端口。
pub trait CostLedger: Send + Sync {
    /// 记录一次成本估算。
    fn record(&self, estimate: &CostEstimate);
    /// 返回当前累计快照。
    fn summary(&self) -> CostSummary;
}

/// 进程内成本账本；后续可替换为 SQLite 持久化实现。
#[derive(Debug, Default)]
pub struct InMemoryCostLedger {
    summary: Mutex<CostSummary>,
}

impl CostLedger for InMemoryCostLedger {
    fn record(&self, estimate: &CostEstimate) {
        let mut summary = self
            .summary
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        summary.requests = summary.requests.saturating_add(1);
        summary.input_tokens = summary
            .input_tokens
            .saturating_add(estimate.usage.input_tokens);
        summary.output_tokens = summary
            .output_tokens
            .saturating_add(estimate.usage.output_tokens);
        summary.total_cost_micros = summary
            .total_cost_micros
            .saturating_add(estimate.total_cost_micros);
        match estimate.source {
            CostSource::Catalog => {
                summary.catalog_priced_requests = summary.catalog_priced_requests.saturating_add(1);
            }
            CostSource::UnknownModel => {
                summary.unknown_pricing_requests =
                    summary.unknown_pricing_requests.saturating_add(1);
            }
        }
        let entry = summary
            .by_model
            .entry(estimate.model.clone())
            .or_insert_with(|| ModelCostSummary {
                model: estimate.model.clone(),
                ..ModelCostSummary::default()
            });
        entry.requests = entry.requests.saturating_add(1);
        entry.input_tokens = entry
            .input_tokens
            .saturating_add(estimate.usage.input_tokens);
        entry.output_tokens = entry
            .output_tokens
            .saturating_add(estimate.usage.output_tokens);
        entry.total_cost_micros = entry
            .total_cost_micros
            .saturating_add(estimate.total_cost_micros);
    }

    fn summary(&self) -> CostSummary {
        self.summary
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}
