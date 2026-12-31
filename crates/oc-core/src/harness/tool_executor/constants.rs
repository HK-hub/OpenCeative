//! 工具执行管线的状态文本、错误消息与遥测键。

pub(super) const STATUS_OK: &str = crate::constants::event_status::OK;
pub(super) const STATUS_ERROR: &str = "error";
pub(super) const STATUS_DENIED: &str = "denied";
pub(super) const STATUS_REJECTED: &str = "rejected";
pub(super) const STATUS_UNKNOWN_TOOL: &str = "unknown_tool";
pub(super) const STATUS_TOOL_NOT_ALLOWED: &str = "tool_not_allowed";
pub(super) const STATUS_TOOL_DISABLED: &str = "tool_disabled";
pub(super) const STATUS_INVALID_ARGUMENTS: &str = "invalid_arguments";
pub(super) const STATUS_HOOK_BLOCKED: &str = "hook_blocked";
pub(super) const STATUS_EXECUTION_ENVIRONMENT_ERROR: &str = "execution_environment_error";
pub(super) const APPROVAL_DECISION_ALLOW: &str = "allow";
pub(super) const APPROVAL_DECISION_ALLOW_SESSION: &str = "allow_session";
pub(super) const APPROVAL_DECISION_ALLOW_ALWAYS: &str = "allow_always";
pub(super) const APPROVAL_DECISION_DENY: &str = "deny";
pub(super) const APPROVAL_DECISION_EXPIRED: &str = "expired";
pub(super) const APPROVAL_SUMMARY_LIMIT: usize = 300;
pub(super) const REJECTED_BY_USER: &str = "用户拒绝了该工具调用。";
pub(super) const APPROVAL_EXPIRED_MESSAGE: &str = "审批请求已过期，工具调用已拒绝。";
pub(super) const DENIED_BY_POLICY: &str = "策略禁止该工具调用。";
pub(super) const UNKNOWN_TOOL_PREFIX: &str = "未知工具：";
/// 工具不在当前步骤快照中的错误前缀。
pub(super) const TOOL_SNAPSHOT_MISSING_PREFIX: &str = "工具不在本步骤工具快照中：";
pub(super) const TOOL_NOT_ALLOWED_SUFFIX: &str = "不在当前模式或 Agent 白名单内";
pub(super) const TOOL_DISABLED_SUFFIX: &str = "已通过配置禁用";
pub(super) const SUBAGENT_GOAL_DENIED: &str = "子代理会话不支持目标管理";
pub(super) const INVALID_ARGUMENTS_PREFIX: &str = "工具参数不是合法 JSON：";
pub(super) const SCHEMA_INVALID_PREFIX: &str = "工具参数不符合 schema：";
pub(super) const TOOL_FAILED_PREFIX: &str = "工具执行失败：";
pub(super) const EXECUTION_ENVIRONMENT_PREFIX: &str = "执行环境不可用：";
pub(super) const OBLIGATION_ENVIRONMENT_PREFIX: &str = "策略要求的最小执行环境不满足：";
pub(super) const TELEMETRY_TOOL_ATTR: &str = crate::harness::telemetry::ATTR_TOOL;
