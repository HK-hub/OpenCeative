//! 持久化模型调用账单查询协议 DTO。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `runtime.cost` 请求参数；全部过滤条件可选。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RuntimeCostParams {
    /// 限定项目标识。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// 限定会话标识。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// 限定模型标识。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// 起始时间（含），UTC Unix 毫秒。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_ms: Option<u64>,
    /// 结束时间（不含），UTC Unix 毫秒。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_ms: Option<u64>,
}

/// 单个模型的成本汇总。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ModelCostSummaryDto {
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
    /// 累计估算成本（micro-USD）。
    pub total_cost_micros: u64,
}

/// `runtime.cost` 返回的持久化账单汇总。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RuntimeCostResult {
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
    /// 累计估算成本（micro-USD）。
    pub total_cost_micros: u64,
    /// 使用目录定价的调用次数。
    pub catalog_priced_requests: u64,
    /// 未命中目录定价的调用次数。
    pub unknown_pricing_requests: u64,
    /// 按模型分组的明细。
    pub by_model: Vec<ModelCostSummaryDto>,
}
