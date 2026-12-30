//! 评测重复试验与 pass@k 统计。
//!
//! `trials` 表示同一场景独立执行的次数；每次执行使用全新工作区、内存存储与
//! Provider 句柄，避免状态泄漏。`pass_at_k` 使用无偏估计
//! `1 - C(n-c,k)/C(n,k)`，与 HumanEval 的 pass@k 定义一致；不引入额外依赖。

use serde::{Deserialize, Serialize};

use super::types::EvalError;

/// 默认每个场景只执行一次。
pub const DEFAULT_EVAL_TRIALS: u32 = 1;
/// 单场景最多重复次数。
pub const MAX_EVAL_TRIALS: u32 = 20;
/// judge rubric 最大字符数。
pub const MAX_EVAL_JUDGE_RUBRIC_CHARS: usize = 4_000;

/// 场景重复试验配置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvalTrials {
    /// 独立执行次数（1..=`MAX_EVAL_TRIALS`）。
    pub trials: u32,
    /// 可选 pass@k 的 k 值（1..=trials）。
    pub pass_at_k: Option<u32>,
    /// 可选 LLM-as-judge 评分标准；设置后必须注入 `EvalJudge`。
    pub judge_rubric: Option<String>,
}

impl Default for EvalTrials {
    fn default() -> Self {
        Self {
            trials: DEFAULT_EVAL_TRIALS,
            pass_at_k: None,
            judge_rubric: None,
        }
    }
}

impl EvalTrials {
    /// 校验重复次数、k 值与评分标准长度。
    pub fn validate(&self) -> Result<(), EvalError> {
        if !(1..=MAX_EVAL_TRIALS).contains(&self.trials) {
            return Err(EvalError::InvalidScenario(format!(
                "trials 必须在 1..={MAX_EVAL_TRIALS} 之间"
            )));
        }
        if let Some(k) = self.pass_at_k
            && (k == 0 || k > self.trials)
        {
            return Err(EvalError::InvalidScenario(format!(
                "pass_at_k 必须在 1..={} 之间",
                self.trials
            )));
        }
        if let Some(rubric) = &self.judge_rubric
            && (rubric.trim().is_empty() || rubric.chars().count() > MAX_EVAL_JUDGE_RUBRIC_CHARS)
        {
            return Err(EvalError::InvalidScenario(format!(
                "judge_rubric 必须非空且不超过 {MAX_EVAL_JUDGE_RUBRIC_CHARS} 字符"
            )));
        }
        Ok(())
    }
}

/// 单场景重复试验与 judge 汇总。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalTrialSummary {
    /// 实际执行次数。
    pub trials: u32,
    /// 通过的试验次数。
    pub passed: u32,
    /// pass@k 估计值（0.0..=1.0）；未配置 k 时为 `None`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pass_at_k: Option<f64>,
    /// 最近一次 judge 结论；未启用 judge 时为 `None`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub judge: Option<EvalJudgeVerdict>,
}

impl Default for EvalTrialSummary {
    fn default() -> Self {
        Self {
            trials: DEFAULT_EVAL_TRIALS,
            passed: 0,
            pass_at_k: None,
            judge: None,
        }
    }
}

/// judge 结论。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvalJudgeVerdict {
    /// 是否满足评分标准。
    pub passed: bool,
    /// 可选理由。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// 无偏 pass@k 估计；参数非法或没有通过试验时返回 0。
pub fn pass_at_k(trials: u32, passed: u32, k: u32) -> f64 {
    if trials == 0 || k == 0 || k > trials || passed == 0 {
        return 0.0;
    }
    let passed = passed.min(trials);
    if trials - passed < k {
        return 1.0;
    }
    // 1 - Π_{i=0}^{k-1} (n-c-i)/(n-i)，使用 f64 逐步相乘避免阶乘溢出。
    let mut ratio = 1.0_f64;
    for index in 0..k {
        let numerator = f64::from(trials - passed - index);
        let denominator = f64::from(trials - index);
        ratio *= numerator / denominator;
    }
    (1.0 - ratio).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pass_at_k_matches_known_values() {
        assert!((pass_at_k(5, 4, 1) - 0.8).abs() < 1e-9);
        assert!((pass_at_k(5, 2, 2) - 0.7).abs() < 1e-9);
        assert_eq!(pass_at_k(5, 5, 3), 1.0);
        assert_eq!(pass_at_k(5, 0, 1), 0.0);
        assert_eq!(pass_at_k(3, 1, 4), 0.0);
    }
}
