//! 成本记账协调器：计算、入账与遥测指标一次完成。

use std::sync::Arc;

use crate::harness::provider::TokenUsage;
use crate::harness::telemetry::TelemetrySink;

use super::calculator::{CostCalculator, CostEstimate};
use super::ledger::{CostLedger, CostSummary};

const COST_METRIC: &str = "tokens.cost_micros";
const COST_MODEL_ATTR: &str = "model";
const COST_SOURCE_ATTR: &str = "cost_source";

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

    /// 计算并记录一次用量成本，同时上报 `tokens.cost_micros` 指标。
    pub fn record(&self, model: &str, usage: TokenUsage) -> CostEstimate {
        let estimate = self.calculator.estimate(model, usage);
        self.ledger.record(&estimate);
        let attrs = [
            (COST_MODEL_ATTR, estimate.model.as_str()),
            (COST_SOURCE_ATTR, estimate.source.as_str()),
        ];
        self.telemetry
            .counter(COST_METRIC, estimate.total_cost_micros, &attrs);
        estimate
    }

    /// 返回当前账本累计。
    pub fn summary(&self) -> CostSummary {
        self.ledger.summary()
    }
}
