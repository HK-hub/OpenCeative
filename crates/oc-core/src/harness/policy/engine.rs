//! code 模式默认策略与兼容规则引擎封装。

use oc_protocol::{ApprovalRisk, tools};

use super::ports::PolicyEvaluator;
use super::rules::{PolicyRule, RulePolicyEvaluator};
use super::types::{PolicyAction, PolicyDecision, PolicyInput};

const DEFAULT_PRIORITY: i32 = 0;
const CUSTOM_RULE_PRIORITY: i32 = 10;
const READ_ONLY_TOOLS: [&str; 5] = [
    tools::READ_FILE,
    tools::LIST_DIR,
    tools::GLOB,
    tools::GREP,
    tools::TODO_WRITE,
];
const MUTATING_TOOLS: [&str; 5] = [
    tools::WRITE_FILE,
    tools::EDIT_FILE,
    tools::DELETE_FILE,
    tools::MOVE_FILE,
    tools::RUN_COMMAND,
];

/// 兼容旧调用的规则引擎封装；内部委托 [`RulePolicyEvaluator`]。
#[derive(Debug, Clone, Default)]
pub struct PolicyEngine {
    evaluator: RulePolicyEvaluator,
}

impl PolicyEngine {
    /// 创建 code 模式默认策略。
    ///
    /// 只读工具默认放行；写入、删除、移动与命令执行默认进入审批；
    /// 未知工具按风险等级回退，高风险不会静默放行。
    pub fn default_code() -> Self {
        let mut rules = default_rules(&READ_ONLY_TOOLS, PolicyAction::Allow, "只读工具");
        rules.extend(default_rules(
            &MUTATING_TOOLS,
            PolicyAction::Ask,
            "变更型工具",
        ));
        Self {
            evaluator: RulePolicyEvaluator::new(rules),
        }
    }

    /// 添加或覆盖单个工具的规则（更高优先级）。
    pub fn with_rule(self, tool_name: impl Into<String>, action: PolicyAction) -> Self {
        let tool_name = tool_name.into();
        let mut evaluator = self.evaluator;
        evaluator.add_rule(
            PolicyRule::tool(
                format!("custom:{tool_name}"),
                tool_name.clone(),
                action,
                format!("自定义规则覆盖工具 {tool_name}"),
            )
            .with_priority(CUSTOM_RULE_PRIORITY),
        );
        Self { evaluator }
    }

    /// 兼容旧接口：仅按工具名/风险返回动作。
    pub fn decide(&self, tool_name: &str, risk: ApprovalRisk) -> PolicyAction {
        self.evaluator
            .evaluate(&PolicyInput::simple(tool_name, risk))
            .action
    }
}

impl PolicyEvaluator for PolicyEngine {
    fn evaluate(&self, input: &PolicyInput) -> PolicyDecision {
        self.evaluator.evaluate(input)
    }
}

fn default_rules(tools: &[&str], action: PolicyAction, kind: &str) -> Vec<PolicyRule> {
    tools
        .iter()
        .enumerate()
        .map(|(index, tool)| {
            let prefix = match action {
                PolicyAction::Allow => "default:allow",
                PolicyAction::Ask => "default:ask",
                PolicyAction::Deny => "default:deny",
            };
            let reason = match action {
                PolicyAction::Allow => format!("{kind} {tool} 默认放行"),
                PolicyAction::Ask => format!("{kind} {tool} 需要人工审批"),
                PolicyAction::Deny => format!("{kind} {tool} 默认拒绝"),
            };
            PolicyRule::tool(format!("{prefix}:{index}:{tool}"), *tool, action, reason)
                .with_priority(DEFAULT_PRIORITY)
        })
        .collect()
}
