//! 评测 SLO 阈值：对离线 [`EvalReport`] 的固定指标做回归校验并输出可读违反项。

use serde::{Deserialize, Serialize};

use super::types::{EvalError, EvalReport};

/// 评测 SLO 阈值；字段全部必填，配置文件使用 snake_case JSON。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvalSloThresholds {
    /// 最低成功率（0.0..=1.0）。
    pub min_success_rate: f64,
    /// 整套评测允许的最大累计成本（micro-USD）。
    pub max_cost_micros: u64,
    /// 场景耗时 p95 上限（毫秒）。
    pub max_latency_p95_ms: u64,
    /// 允许的最大模型调用总次数。
    pub max_model_calls: u64,
    /// 允许的最大工具调用总次数。
    pub max_tool_calls: u64,
}

impl EvalSloThresholds {
    /// 从 JSON 文本解析并校验阈值。
    ///
    /// # Errors
    /// JSON 语法错误、未知字段或 `min_success_rate` 超出 `0.0..=1.0` 时返回
    /// [`EvalError::Slo`]。
    pub fn from_json(json: &str) -> Result<Self, EvalError> {
        let thresholds: Self = serde_json::from_str(json)
            .map_err(|error| EvalError::Slo(format!("阈值 JSON 无效：{error}")))?;
        thresholds.validate()?;
        Ok(thresholds)
    }

    /// 校验阈值合法性：成功率必须为有限值且位于 `0.0..=1.0`。
    ///
    /// # Errors
    /// 成功率非法时返回 [`EvalError::Slo`]。
    pub fn validate(&self) -> Result<(), EvalError> {
        if !self.min_success_rate.is_finite() || !(0.0..=1.0).contains(&self.min_success_rate) {
            return Err(EvalError::Slo(format!(
                "min_success_rate 必须在 0.0..=1.0 之间，实际 {}",
                self.min_success_rate
            )));
        }
        Ok(())
    }

    /// 评估评测报告，返回人类可读的违反项列表（为空表示满足全部 SLO）。
    #[must_use]
    pub fn evaluate(&self, report: &EvalReport) -> Vec<String> {
        let summary = &report.summary;
        let mut violations = Vec::new();
        if summary.success_rate + f64::EPSILON < self.min_success_rate {
            violations.push(format!(
                "成功率 {:.4} 低于阈值 {:.4}",
                summary.success_rate, self.min_success_rate
            ));
        }
        if summary.total_cost_micros > self.max_cost_micros {
            violations.push(format!(
                "成本 {} micro-USD 超过阈值 {}",
                summary.total_cost_micros, self.max_cost_micros
            ));
        }
        if summary.latency_p95_ms > self.max_latency_p95_ms {
            violations.push(format!(
                "延迟 p95 {} ms 超过阈值 {} ms",
                summary.latency_p95_ms, self.max_latency_p95_ms
            ));
        }
        if summary.total_model_calls > self.max_model_calls {
            violations.push(format!(
                "模型调用 {} 次超过阈值 {}",
                summary.total_model_calls, self.max_model_calls
            ));
        }
        if summary.total_tool_calls > self.max_tool_calls {
            violations.push(format!(
                "工具调用 {} 次超过阈值 {}",
                summary.total_tool_calls, self.max_tool_calls
            ));
        }
        violations
    }
}
