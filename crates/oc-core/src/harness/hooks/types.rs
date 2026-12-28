//! Hook 事件与决策值对象。

use serde_json::Value;

/// 工具钩子事件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookEvent {
    /// 工具执行前（可阻断）。
    PreToolUse,
    /// 工具执行后（仅观察，不可阻断）。
    PostToolUse,
}

/// 钩子收到的上下文快照。
#[derive(Debug, Clone, PartialEq)]
pub struct HookContext {
    /// 触发事件。
    pub event: HookEvent,
    /// 会话标识。
    pub session_id: String,
    /// 工具名。
    pub tool_name: String,
    /// 调用参数。
    pub arguments: Value,
    /// 工具输出摘要（仅 `PostToolUse` 有值）。
    pub output: Option<String>,
}

/// 钩子决策。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookDecision {
    /// 放行。
    Continue,
    /// 阻断（仅 `PreToolUse` 生效），附带用户可见原因。
    Block {
        /// 阻断原因。
        reason: String,
    },
}

impl HookDecision {
    /// 是否放行。
    pub fn is_continue(&self) -> bool {
        matches!(self, Self::Continue)
    }
}
