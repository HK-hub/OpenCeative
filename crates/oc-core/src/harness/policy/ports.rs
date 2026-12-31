//! 策略评估与护栏端口。

use super::types::{PolicyDecision, PolicyInput};

/// 策略评估端口。
pub trait PolicyEvaluator: Send + Sync {
    /// 评估单次工具调用并返回带解释的决策。
    fn evaluate(&self, input: &PolicyInput) -> PolicyDecision;

    /// 是否已经应用内置护栏。
    ///
    /// 默认值为 `false`；仅有 [`super::PolicyPipeline`] 覆盖为 `true`，
    /// 使组合根在重复装配策略时不会把同一评估器/护栏再包一层。
    fn guardrails_applied(&self) -> bool {
        false
    }
}

/// 护栏端口：在规则引擎之前执行快速拒绝或升级审批。
pub trait Guardrail: Send + Sync {
    /// 护栏名称。
    fn name(&self) -> &'static str;
    /// 检查输入；返回 `None` 表示不干预。
    fn check(&self, input: &PolicyInput) -> Option<PolicyDecision>;
}
