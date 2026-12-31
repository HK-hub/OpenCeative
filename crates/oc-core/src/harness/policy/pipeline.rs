//! 策略责任链管道：护栏优先、多个评估器取最严格决策。

use std::sync::Arc;

use super::guardrails::{DangerousCommandGuardrail, PathEscapeGuardrail};
use super::ports::{Guardrail, PolicyEvaluator};
use super::types::{PolicyAction, PolicyDecision, PolicyInput};

/// 策略管道：先执行护栏，再合并多个评估器，遵循最严格决策。
pub struct PolicyPipeline {
    evaluators: Vec<Arc<dyn PolicyEvaluator>>,
    guardrails: Vec<Arc<dyn Guardrail>>,
}

impl PolicyPipeline {
    /// 创建空管道。
    pub fn new() -> Self {
        Self {
            evaluators: Vec::new(),
            guardrails: Vec::new(),
        }
    }

    /// 使用评估器与内置护栏创建管道。
    pub fn builtin(evaluator: Arc<dyn PolicyEvaluator>) -> Self {
        Self {
            evaluators: vec![evaluator],
            guardrails: vec![
                Arc::new(PathEscapeGuardrail),
                Arc::new(DangerousCommandGuardrail),
            ],
        }
    }

    /// 幂等应用内置护栏：未包裹的评估器包一层；已包裹的直接返回。
    ///
    /// 组合根（`Harness`）与测试/嵌入入口可能传入裸 `PolicyEvaluator` 或
    /// 已构造的 `PolicyPipeline`；该方法保证任意路径下护栏与规则只评估一次。
    pub fn ensure_builtin(policy: Arc<dyn PolicyEvaluator>) -> Arc<dyn PolicyEvaluator> {
        if policy.guardrails_applied() {
            policy
        } else {
            Arc::new(Self::builtin(policy))
        }
    }

    /// 追加评估器。
    pub fn with_evaluator(mut self, evaluator: Arc<dyn PolicyEvaluator>) -> Self {
        self.evaluators.push(evaluator);
        self
    }

    /// 追加护栏。
    pub fn with_guardrail(mut self, guardrail: Arc<dyn Guardrail>) -> Self {
        self.guardrails.push(guardrail);
        self
    }

    /// 返回已注册护栏名称，用于诊断。
    pub fn guardrail_names(&self) -> Vec<&'static str> {
        self.guardrails
            .iter()
            .map(|guardrail| guardrail.name())
            .collect()
    }
}

impl Default for PolicyPipeline {
    fn default() -> Self {
        Self::new()
    }
}

impl PolicyEvaluator for PolicyPipeline {
    fn evaluate(&self, input: &PolicyInput) -> PolicyDecision {
        let mut strictest: Option<PolicyDecision> = None;
        for guardrail in &self.guardrails {
            if let Some(decision) = guardrail.check(input) {
                if decision.action == PolicyAction::Deny {
                    return decision;
                }
                strictest = stricter(strictest, decision);
            }
        }
        for evaluator in &self.evaluators {
            let decision = evaluator.evaluate(input);
            if decision.action == PolicyAction::Deny {
                return decision;
            }
            strictest = stricter(strictest, decision);
        }
        strictest.unwrap_or_else(|| PolicyDecision::ask("默认策略：未命中任何规则，拒绝自动执行"))
    }

    fn guardrails_applied(&self) -> bool {
        true
    }
}

fn stricter(current: Option<PolicyDecision>, candidate: PolicyDecision) -> Option<PolicyDecision> {
    match current {
        Some(existing) if existing.action.severity() >= candidate.action.severity() => {
            Some(existing)
        }
        _ => Some(candidate),
    }
}
