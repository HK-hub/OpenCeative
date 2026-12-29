//! 声明式规则、规则评估器与风险兜底决策。

use oc_protocol::ApprovalRisk;

use super::ports::PolicyEvaluator;
use super::scope::PolicyRuleScope;
use super::subject::PolicySubject;
use super::types::{PolicyAction, PolicyDecision, PolicyInput, PolicyObligations};

/// 声明式策略规则。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyRule {
    /// 规则唯一标识，用于解释与审计。
    pub id: String,
    /// 作用域约束。
    pub scope: PolicyRuleScope,
    /// 匹配主体。
    pub subject: PolicySubject,
    /// 命中后的处置。
    pub effect: PolicyAction,
    /// 优先级（越大越优先）。
    pub priority: i32,
    /// 命中后的义务。
    pub obligations: PolicyObligations,
    /// 人类可读原因。
    pub reason: String,
}

impl PolicyRule {
    /// 创建工具级规则。
    pub fn tool(
        id: impl Into<String>,
        tool_name: impl Into<String>,
        effect: PolicyAction,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            scope: PolicyRuleScope::default(),
            subject: PolicySubject::Tool(tool_name.into()),
            effect,
            priority: 0,
            obligations: PolicyObligations::default(),
            reason: reason.into(),
        }
    }

    /// 设置作用域。
    pub fn with_scope(mut self, scope: PolicyRuleScope) -> Self {
        self.scope = scope;
        self
    }

    /// 设置优先级。
    pub fn with_priority(mut self, priority: i32) -> Self {
        self.priority = priority;
        self
    }

    /// 设置义务。
    pub fn with_obligations(mut self, obligations: PolicyObligations) -> Self {
        self.obligations = obligations;
        self
    }
}

/// 声明式规则评估器。
#[derive(Debug, Clone, Default)]
pub struct RulePolicyEvaluator {
    rules: Vec<PolicyRule>,
}

impl RulePolicyEvaluator {
    /// 使用给定规则创建评估器。
    pub fn new(rules: Vec<PolicyRule>) -> Self {
        Self { rules }
    }

    /// 追加一条规则。
    pub fn add_rule(&mut self, rule: PolicyRule) {
        self.rules.push(rule);
    }

    /// 追加一条规则并返回自身，便于组合根/测试链式构造。
    pub fn with_rule(mut self, rule: PolicyRule) -> Self {
        self.rules.push(rule);
        self
    }

    /// 返回当前规则快照。
    pub fn rules(&self) -> &[PolicyRule] {
        &self.rules
    }
}

impl PolicyEvaluator for RulePolicyEvaluator {
    fn evaluate(&self, input: &PolicyInput) -> PolicyDecision {
        self.evaluate_matched(input)
            .unwrap_or_else(|| default_risk_decision(input.risk))
    }
}

impl RulePolicyEvaluator {
    /// 仅返回显式命中规则的决策；未命中返回 `None`。
    pub fn evaluate_matched(&self, input: &PolicyInput) -> Option<PolicyDecision> {
        let mut best: Option<(&PolicyRule, (i32, usize, usize))> = None;
        for rule in &self.rules {
            if !rule.scope.matches(&input.scope) || !rule.subject.matches(input) {
                continue;
            }
            let rank = (
                rule.priority,
                rule.subject.specificity(),
                rule.scope.specificity(),
            );
            if should_replace(best, rule, rank) {
                best = Some((rule, rank));
            }
        }
        best.map(decision_from_rule)
    }
}

fn should_replace(
    best: Option<(&PolicyRule, (i32, usize, usize))>,
    candidate: &PolicyRule,
    rank: (i32, usize, usize),
) -> bool {
    match best {
        None => true,
        Some((current, current_rank)) => {
            rank > current_rank
                || (rank == current_rank && candidate.effect.severity() > current.effect.severity())
        }
    }
}

fn decision_from_rule((rule, _): (&PolicyRule, (i32, usize, usize))) -> PolicyDecision {
    PolicyDecision {
        action: rule.effect,
        reason: rule.reason.clone(),
        matched_rule: Some(rule.id.clone()),
        obligations: rule.obligations.clone(),
    }
}

/// 未命中规则时按工具风险等级给出保守默认决策。
pub fn default_risk_decision(risk: ApprovalRisk) -> PolicyDecision {
    match risk {
        ApprovalRisk::Low => PolicyDecision::allow("默认策略：低风险工具允许执行"),
        ApprovalRisk::Medium => PolicyDecision::ask("默认策略：中风险工具需要审批"),
        ApprovalRisk::High => PolicyDecision::ask("默认策略：高风险工具需要审批"),
    }
}
