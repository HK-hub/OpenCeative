//! 成本记账协调器：计算、账单明细落库与遥测指标一次完成。

use std::sync::Arc;

use crate::domain::models::{CostQuery, ModelCallKind, ModelCallRecord};
use crate::harness::provider::TokenUsage;
use crate::harness::telemetry::TelemetrySink;

use super::calculator::{CostCalculator, CostEstimate};
use super::error::{CostError, CostFuture};
use super::ledger::{CostLedger, CostSummary};

const COST_METRIC: &str = "tokens.cost_micros";
const COST_MODEL_ATTR: &str = "model";
const COST_SOURCE_ATTR: &str = "cost_source";
const UNKNOWN_PROVIDER: &str = "unknown";

/// 一次模型调用账单上下文。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CostRecordRequest {
    /// 本次调用唯一标识。
    pub id: String,
    /// 所属项目。
    pub project_id: String,
    /// 所属会话。
    pub session_id: String,
    /// 所属 run；手动压缩为空。
    pub run_id: Option<String>,
    /// 所属 turn；手动压缩为空。
    pub turn_id: Option<String>,
    /// 调用类型。
    pub kind: ModelCallKind,
    /// 模型标识。
    pub model: String,
    /// Provider 用量。
    pub usage: TokenUsage,
    /// 调用耗时（毫秒）。
    pub latency_ms: u64,
    /// 完成时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
}

/// 成本记账器；Driver 与压缩流程通过它统一记账。
pub struct CostRecorder {
    calculator: Arc<dyn CostCalculator>,
    ledger: Arc<dyn CostLedger>,
    telemetry: Arc<dyn TelemetrySink>,
}

impl CostRecorder {
    /// 组合成本计算器、账本与遥测接收器。
    pub fn new(
        calculator: Arc<dyn CostCalculator>,
        ledger: Arc<dyn CostLedger>,
        telemetry: Arc<dyn TelemetrySink>,
    ) -> Self {
        Self {
            calculator,
            ledger,
            telemetry,
        }
    }

    /// 计算成本、写入持久化账本并上报 `tokens.cost_micros` 指标。
    pub fn record(
        &self,
        request: CostRecordRequest,
    ) -> CostFuture<'_, Result<CostEstimate, CostError>> {
        Box::pin(async move {
            let estimate = self.calculator.estimate(&request.model, request.usage);
            let record = ModelCallRecord {
                id: request.id,
                project_id: request.project_id,
                session_id: request.session_id,
                run_id: request.run_id,
                turn_id: request.turn_id,
                kind: request.kind,
                provider: estimate
                    .provider
                    .clone()
                    .unwrap_or_else(|| UNKNOWN_PROVIDER.to_owned()),
                model: estimate.model.clone(),
                input_tokens: estimate.usage.input_tokens,
                output_tokens: estimate.usage.output_tokens,
                cache_read_tokens: estimate.usage.cache_read_tokens,
                cache_write_tokens: estimate.usage.cache_write_tokens,
                input_cost_micros: estimate.input_cost_micros,
                output_cost_micros: estimate.output_cost_micros,
                total_cost_micros: estimate.total_cost_micros,
                cost_source: estimate.source,
                latency_ms: request.latency_ms,
                created_at_ms: request.created_at_ms,
            };
            self.ledger.record(record).await?;
            let attrs = [
                (COST_MODEL_ATTR, estimate.model.as_str()),
                (COST_SOURCE_ATTR, estimate.source.as_str()),
            ];
            self.telemetry
                .counter(COST_METRIC, estimate.total_cost_micros, &attrs);
            Ok(estimate)
        })
    }

    /// 按查询条件返回账本汇总。
    pub fn summary(&self, query: CostQuery) -> CostFuture<'_, Result<CostSummary, CostError>> {
        self.ledger.summary(query)
    }
}
