//! RPC 层稳定文本常量，避免散落魔法字符串。

pub(super) const EXECUTION_ENVIRONMENT_NATIVE: &str = "native";
pub(super) const EXECUTION_ENVIRONMENT_SANDBOXED: &str = "sandboxed";
pub(super) const APPROVAL_DECISION_ALLOW: &str = "allow";
pub(super) const APPROVAL_DECISION_ALLOW_SESSION: &str = "allow_session";
pub(super) const APPROVAL_DECISION_ALLOW_ALWAYS: &str = "allow_always";
pub(super) const APPROVAL_DECISION_DENY: &str = "deny";
pub(super) const STORE_ERROR_LOG: &str = "store operation failed";
pub(super) const CONFIG_STORE_ERROR_LOG: &str = "config store operation failed";
pub(super) const PROVIDER_ERROR_LOG: &str = "模型 Provider 调用失败";
pub(super) const TURN_FAILED_LOG: &str = "Agent turn 执行失败";
pub(super) const COST_QUERY_ERROR_LOG: &str = "持久化账单查询失败";
