//! 基于 `ModelCatalog` 的成本估算实现。

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::harness::provider::{ModelCatalog, TokenUsage};

/// 成本估算来源；明确区分目录估算与未知模型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CostSource {
    /// 使用模型目录声明的 USD/百万 token 价格估算。
    Catalog,
    /// 目录未命中，成本为 0 但不代表免费。
    UnknownModel,
}

impl CostSource {
    /// 返回稳定来源名称。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Catalog => "catalog",
            Self::UnknownModel => "unknown_model",
        }
    }

    /// 从持久化字符串解析来源。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "catalog" => Some(Self::Catalog),
            "unknown_model" => Some(Self::UnknownModel),
            _ => None,
        }
    }
}

/// 一次模型调用的成本估算；金额使用微美元整数（1e-6 USD）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CostEstimate {
    /// 解析后的模型标识；未知模型保存请求原值。
    pub model: String,
    /// Provider 报告的 token 用量。
    pub usage: TokenUsage,
    /// 输入 token 估算成本（微美元）。
    pub input_cost_micros: u64,
    /// 输出 token 估算成本（微美元）。
    pub output_cost_micros: u64,
    /// 总估算成本（微美元）。
    pub total_cost_micros: u64,
    /// 估算来源。
    pub source: CostSource,
    /// 模型目录解析出的 Provider 协议标识；未知模型为 `None`。
    pub provider: Option<String>,
}

/// 成本计算端口。
pub trait CostCalculator: Send + Sync {
    /// 根据模型标识与用量估算单次调用成本；不得因未知模型报错或返回虚假账单。
    fn estimate(&self, model: &str, usage: TokenUsage) -> CostEstimate;
}

/// 使用 `ModelCatalog` 价格的默认成本计算器。
pub struct CatalogCostCalculator {
    catalog: Arc<dyn ModelCatalog>,
}

impl CatalogCostCalculator {
    /// 使用模型目录创建计算器。
    pub fn new(catalog: Arc<dyn ModelCatalog>) -> Self {
        Self { catalog }
    }
}

impl CostCalculator for CatalogCostCalculator {
    fn estimate(&self, model: &str, usage: TokenUsage) -> CostEstimate {
        match self.catalog.resolve(model) {
            Ok(descriptor) => {
                let cache_read_tokens = usage.cache_read_tokens.min(usage.input_tokens);
                let remaining = usage.input_tokens.saturating_sub(cache_read_tokens);
                let cache_write_tokens = usage.cache_write_tokens.min(remaining);
                let uncached_input_tokens = remaining.saturating_sub(cache_write_tokens);
                let input_cost_micros =
                    tokens_to_micros(uncached_input_tokens, descriptor.input_cost_per_million)
                        .saturating_add(tokens_to_micros(
                            cache_read_tokens,
                            descriptor.cache_read_cost_per_million,
                        ))
                        .saturating_add(tokens_to_micros(
                            cache_write_tokens,
                            descriptor.cache_write_cost_per_million,
                        ));
                let output_cost_micros =
                    tokens_to_micros(usage.output_tokens, descriptor.output_cost_per_million);
                CostEstimate {
                    model: descriptor.id,
                    usage,
                    input_cost_micros,
                    output_cost_micros,
                    total_cost_micros: input_cost_micros.saturating_add(output_cost_micros),
                    source: CostSource::Catalog,
                    provider: Some(descriptor.provider.as_str().to_owned()),
                }
            }
            Err(_) => CostEstimate {
                model: model.to_owned(),
                usage,
                input_cost_micros: 0,
                output_cost_micros: 0,
                total_cost_micros: 0,
                source: CostSource::UnknownModel,
                provider: None,
            },
        }
    }
}

/// 将 `tokens × USD/百万 token` 换算为微美元。
///
/// 因为 `tokens × (USD / 1_000_000) × 1_000_000 = tokens × USD/百万 token`，
/// 结果直接是微美元；四舍五入并饱和到 `u64::MAX`。
fn tokens_to_micros(tokens: u64, price_per_million_usd: f64) -> u64 {
    if tokens == 0 || !price_per_million_usd.is_finite() || price_per_million_usd <= 0.0 {
        return 0;
    }
    let cost = tokens as f64 * price_per_million_usd;
    if !cost.is_finite() || cost >= u64::MAX as f64 {
        return u64::MAX;
    }
    cost.round() as u64
}
