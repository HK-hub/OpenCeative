//! 权限模式与配置规则的动态策略评估器。

use std::sync::Arc;

use oc_protocol::tools;

use crate::harness::settings::{HarnessSettings, SettingsProvider};

use super::defaults::default_code_rules;
use super::ports::PolicyEvaluator;
use super::rules::{PolicyRule, RulePolicyEvaluator};
use super::settings::{EDIT_TOOLS, PermissionMode};
use super::subject::PolicySubject;
use super::types::{PolicyAction, PolicyDecision, PolicyInput};

const MODE_RULE_PRIORITY: i32 = 0;
const PLAN_DENY_PRIORITY: i32 = 1_000;
const PLAN_DENIED_TOOLS: [&str; 6] = [
    tools::WRITE_FILE,
    tools::EDIT_FILE,
    tools::DELETE_FILE,
    tools::MOVE_FILE,
    tools::RUN_COMMAND,
    tools::BACKGROUND_START,
];

/// 每次评估读取当前设置快照，使权限模式与规则支持热更新。
pub struct PermissionPolicyEvaluator {
    settings: Arc<dyn SettingsProvider>,
}

impl PermissionPolicyEvaluator {
    /// 注入设置提供者。
    pub fn new(settings: Arc<dyn SettingsProvider>) -> Self {
        Self { settings }
    }
}

impl PolicyEvaluator for PermissionPolicyEvaluator {
    fn evaluate(&self, input: &PolicyInput) -> PolicyDecision {
        let snapshot = input
            .settings
            .clone()
            .unwrap_or_else(|| self.settings.snapshot());
        evaluate_permission(&snapshot, input)
    }
}

fn evaluate_permission(settings: &HarnessSettings, input: &PolicyInput) -> PolicyDecision {
    let configured = || {
        RulePolicyEvaluator::new(
            settings
                .permission
                .rules
                .iter()
                .map(super::settings::PermissionRuleConfig::to_rule)
                .collect(),
        )
    };
    match settings.permission.mode {
        PermissionMode::Bypass => match configured().evaluate_matched(input) {
            Some(decision) if decision.action == PolicyAction::Deny => decision,
            _ => PolicyDecision::allow("权限模式 bypass：放行工具调用（护栏仍生效）"),
        },
        PermissionMode::Plan => {
            let rules = with_plan_rules(settings);
            RulePolicyEvaluator::new(rules).evaluate(input)
        }
        PermissionMode::AcceptEdits => {
            let rules = with_accept_edits_rules(settings);
            RulePolicyEvaluator::new(rules).evaluate(input)
        }
        PermissionMode::Default => {
            let mut rules = default_code_rules();
            rules.extend(
                settings
                    .permission
                    .rules
                    .iter()
                    .map(super::settings::PermissionRuleConfig::to_rule),
            );
            RulePolicyEvaluator::new(rules).evaluate(input)
        }
    }
}

fn with_plan_rules(settings: &HarnessSettings) -> Vec<PolicyRule> {
    let mut rules = default_code_rules();
    rules.extend(plan_deny_rules());
    rules.extend(
        settings
            .permission
            .rules
            .iter()
            .map(super::settings::PermissionRuleConfig::to_rule),
    );
    rules
}

fn plan_deny_rules() -> Vec<PolicyRule> {
    PLAN_DENIED_TOOLS
        .iter()
        .map(|tool| {
            PolicyRule::tool(
                format!("mode:plan:deny:{tool}"),
                *tool,
                PolicyAction::Deny,
                format!("权限模式 plan 禁止变更工具 {tool}"),
            )
            .with_priority(PLAN_DENY_PRIORITY)
        })
        .collect()
}

fn with_accept_edits_rules(settings: &HarnessSettings) -> Vec<PolicyRule> {
    let mut rules: Vec<PolicyRule> = default_code_rules()
        .into_iter()
        .filter(|rule| !is_edit_tool_rule(rule))
        .collect();
    for tool in EDIT_TOOLS {
        rules.push(
            PolicyRule::tool(
                format!("mode:accept_edits:allow:{tool}"),
                tool,
                PolicyAction::Allow,
                format!("权限模式 accept_edits 自动允许 {tool}"),
            )
            .with_priority(MODE_RULE_PRIORITY),
        );
    }
    rules.extend(
        settings
            .permission
            .rules
            .iter()
            .map(super::settings::PermissionRuleConfig::to_rule),
    );
    rules
}

fn is_edit_tool_rule(rule: &PolicyRule) -> bool {
    matches!(
        &rule.subject,
        PolicySubject::Tool(tool) if EDIT_TOOLS.contains(&tool.as_str())
    )
}
