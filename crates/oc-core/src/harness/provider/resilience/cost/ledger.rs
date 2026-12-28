//! 成本账本端口、汇总类型与测试用内存实现。

use std::collections::BTreeMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::domain::models::{CostQuery, ModelCallRecord};

use super::calculator::CostSource;
use super::error::{CostError, CostFuture};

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
    /// 累计缓存读取 token。
    pub cache_read_tokens: u64,
    /// 累计缓存写入 token。
    pub cache_write_tokens: u64,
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
    /// 累计缓存读取 token。
    pub cache_read_tokens: u64,
    /// 累计缓存写入 token。
    pub cache_write_tokens: u64,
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
    /// 追加一条模型调用账单。
    fn record(&self, record: ModelCallRecord) -> CostFuture<'_, Result<(), CostError>>;
    /// 按过滤条件汇总成本。
    fn summary(&self, query: CostQuery) -> CostFuture<'_, Result<CostSummary, CostError>>;
}

/// 进程内成本账本；仅用于白盒测试与临时替身，生产由持久化仓储实现。
#[derive(Debug, Default)]
pub struct InMemoryCostLedger {
    records: Mutex<Vec<ModelCallRecord>>,
}

impl CostLedger for InMemoryCostLedger {
    fn record(&self, record: ModelCallRecord) -> CostFuture<'_, Result<(), CostError>> {
        Box::pin(async move {
            self.records
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(record);
            Ok(())
        })
    }

    fn summary(&self, query: CostQuery) -> CostFuture<'_, Result<CostSummary, CostError>> {
        Box::pin(async move {
            let records = self
                .records
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            Ok(aggregate_records(
                records
                    .iter()
                    .filter(|record| matches_query(record, &query)),
            ))
        })
    }
}

/// 将调用明细聚合为汇总；所有计数使用饱和加法。
pub fn aggregate_records<'a>(records: impl Iterator<Item = &'a ModelCallRecord>) -> CostSummary {
    let mut summary = CostSummary::default();
    for record in records {
        summary.requests = summary.requests.saturating_add(1);
        summary.input_tokens = summary.input_tokens.saturating_add(record.input_tokens);
        summary.output_tokens = summary.output_tokens.saturating_add(record.output_tokens);
        summary.cache_read_tokens = summary
            .cache_read_tokens
            .saturating_add(record.cache_read_tokens);
        summary.cache_write_tokens = summary
            .cache_write_tokens
            .saturating_add(record.cache_write_tokens);
        summary.total_cost_micros = summary
            .total_cost_micros
            .saturating_add(record.total_cost_micros);
        match record.cost_source {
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
            .entry(record.model.clone())
            .or_insert_with(|| ModelCostSummary {
                model: record.model.clone(),
                ..ModelCostSummary::default()
            });
        entry.requests = entry.requests.saturating_add(1);
        entry.input_tokens = entry.input_tokens.saturating_add(record.input_tokens);
        entry.output_tokens = entry.output_tokens.saturating_add(record.output_tokens);
        entry.cache_read_tokens = entry
            .cache_read_tokens
            .saturating_add(record.cache_read_tokens);
        entry.cache_write_tokens = entry
            .cache_write_tokens
            .saturating_add(record.cache_write_tokens);
        entry.total_cost_micros = entry
            .total_cost_micros
            .saturating_add(record.total_cost_micros);
    }
    summary
}

fn matches_query(record: &ModelCallRecord, query: &CostQuery) -> bool {
    query
        .project_id
        .as_deref()
        .is_none_or(|value| record.project_id == value)
        && query
            .session_id
            .as_deref()
            .is_none_or(|value| record.session_id == value)
        && query
            .model
            .as_deref()
            .is_none_or(|value| record.model == value)
        && query
            .from_ms
            .is_none_or(|value| record.created_at_ms >= value)
        && query.to_ms.is_none_or(|value| record.created_at_ms < value)
}
