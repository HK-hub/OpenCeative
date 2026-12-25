//! 工具调用策略规则：allow / ask / deny。
//!
//! 当前实现以工具名为主进行规则覆盖，未命中时按风险等级回退。
//! 参数前缀、路径范围与项目/模式作用域将在后续版本通过配置扩展。

use std::collections::BTreeMap;

use oc_protocol::{ApprovalRisk, tools};
use serde::{Deserialize, Serialize};

/// 策略引擎对一次工具调用的处置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolicyAction {
    /// 直接允许执行。
    Allow,
    /// 必须经过人工审批。
    Ask,
    /// 直接拒绝，不进入审批。
    Deny,
}

/// 工具级策略覆盖规则。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyRule {
    /// 目标工具名称。
    pub tool_name: String,
    /// 命中该工具时执行的动作。
    pub action: PolicyAction,
}

/// 工具调用策略引擎。
#[derive(Debug, Clone, Default)]
pub struct PolicyEngine {
    rules: BTreeMap<String, PolicyAction>,
}

impl PolicyEngine {
    /// 创建 code 模式默认策略。
    ///
    /// 只读工具默认放行；写入、删除、移动与命令执行默认进入审批；
    /// 未知工具按风险等级回退，高风险不会静默放行。
    pub fn default_code() -> Self {
        let mut engine = Self::default();
        for tool in [tools::READ_FILE, tools::LIST_DIR, tools::TODO_WRITE] {
            engine = engine.with_rule(tool, PolicyAction::Allow);
        }
        for tool in [
            tools::WRITE_FILE,
            tools::EDIT_FILE,
            tools::DELETE_FILE,
            tools::MOVE_FILE,
            tools::RUN_COMMAND,
        ] {
            engine = engine.with_rule(tool, PolicyAction::Ask);
        }
        engine
    }

    /// 添加或覆盖单个工具的规则。
    pub fn with_rule(mut self, tool_name: impl Into<String>, action: PolicyAction) -> Self {
        self.rules.insert(tool_name.into(), action);
        self
    }

    /// 决定工具调用应放行、询问还是拒绝。
    pub fn decide(&self, tool_name: &str, risk: ApprovalRisk) -> PolicyAction {
        if let Some(action) = self.rules.get(tool_name) {
            return *action;
        }
        match risk {
            ApprovalRisk::Low => PolicyAction::Allow,
            ApprovalRisk::Medium | ApprovalRisk::High => PolicyAction::Ask,
        }
    }
}

#[cfg(test)]
mod tests {
    use oc_protocol::{ApprovalRisk, tools};

    use super::{PolicyAction, PolicyEngine};

    #[test]
    fn default_code_policy_allows_reads_and_asks_for_mutations() {
        let engine = PolicyEngine::default_code();
        assert_eq!(
            engine.decide(tools::READ_FILE, ApprovalRisk::Low),
            PolicyAction::Allow
        );
        assert_eq!(
            engine.decide(tools::WRITE_FILE, ApprovalRisk::Medium),
            PolicyAction::Ask
        );
        assert_eq!(
            engine.decide(tools::RUN_COMMAND, ApprovalRisk::High),
            PolicyAction::Ask
        );
        assert_eq!(
            engine.decide("unknown_high_risk", ApprovalRisk::High),
            PolicyAction::Ask
        );
    }

    #[test]
    fn explicit_rule_overrides_default_risk_fallback() {
        let engine = PolicyEngine::default_code().with_rule(tools::RUN_COMMAND, PolicyAction::Deny);
        assert_eq!(
            engine.decide(tools::RUN_COMMAND, ApprovalRisk::High),
            PolicyAction::Deny
        );
    }
}
