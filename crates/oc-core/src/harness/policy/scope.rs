//! 规则作用域约束值对象。

use super::types::PolicyScope;

/// 规则作用域约束；`None` 字段表示通配。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PolicyRuleScope {
    /// 项目 ID。
    pub project_id: Option<String>,
    /// 模式 ID。
    pub mode: Option<String>,
    /// Agent Profile ID。
    pub agent_profile: Option<String>,
    /// 会话 ID。
    pub session_id: Option<String>,
}

impl PolicyRuleScope {
    /// 判断规则作用域是否覆盖本次调用作用域。
    pub(super) fn matches(&self, scope: &PolicyScope) -> bool {
        matches_optional(&self.project_id, &scope.project_id)
            && matches_optional(&self.mode, &scope.mode)
            && matches_optional(&self.agent_profile, &scope.agent_profile)
            && matches_optional(&self.session_id, &scope.session_id)
    }

    /// 规则作用域约束数量越多越具体。
    pub(super) fn specificity(&self) -> usize {
        usize::from(self.project_id.is_some())
            + usize::from(self.mode.is_some())
            + usize::from(self.agent_profile.is_some())
            + usize::from(self.session_id.is_some())
    }
}

fn matches_optional(required: &Option<String>, actual: &Option<String>) -> bool {
    required
        .as_ref()
        .is_none_or(|value| actual.as_ref() == Some(value))
}
