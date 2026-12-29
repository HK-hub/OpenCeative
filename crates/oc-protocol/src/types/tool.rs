//! 工具调用、审批风险、压缩记录与执行 ticket DTO。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 已记录工具调用的生命周期状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ToolStatus {
    /// 模型已提出该工具调用。
    Pending,
    /// 已批准的调用正在执行。
    Running,
    /// 工具执行完成且没有工具级错误。
    Succeeded,
    /// 工具失败或返回执行错误。
    Failed,
    /// 人工或策略拒绝了该调用。
    Rejected,
}

/// 已记录的模型工具调用请求。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ToolCall {
    /// 稳定工具调用标识。
    pub id: String,
    /// 提出该调用的 Agent run。
    pub run_id: String,
    /// 已注册的工具名称。
    pub name: String,
    /// 传给工具、已通过校验的 JSON 参数。
    pub arguments: Value,
    /// 当前执行状态。
    pub status: ToolStatus,
    /// 已签发的单次执行 ticket 标识。
    pub ticket_id: Option<String>,
}

/// 人工审批工具调用时展示的风险级别。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalRisk {
    /// 只读或非破坏性操作。
    Low,
    /// 可能修改文件或访问外部服务的操作。
    Medium,
    /// 破坏性操作或任意命令执行。
    High,
}

/// Active controller 对审批请求给出的决定。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalDecision {
    /// 允许这一精确调用继续执行。
    Allow,
    /// 允许本会话内同名工具后续调用（写入会话级规则）。
    AllowSession,
    /// 始终允许同名工具（写入用户级规则）。
    AllowAlways,
    /// 拒绝调用，模型将收到拒绝结果。
    Deny,
}

/// 执行高风险工具前向人发起的审批请求。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ApprovalRequest {
    /// 稳定审批请求标识。
    pub id: String,
    /// 本审批覆盖的工具调用。
    pub tool_call_id: String,
    /// 用于展示与策略判断的风险分类。
    pub risk: ApprovalRisk,
    /// 对即将审批动作的简明中文摘要。
    pub summary: String,
    /// 可选过期时间，UTC Unix 毫秒。
    pub expires_at_ms: Option<u64>,
    /// 已处理时的决定；待处理时为 `None`。
    pub decision: Option<ApprovalDecision>,
}

/// `approval.list` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ApprovalListParams {
    /// 目标会话标识。
    pub session_id: String,
}

/// `approval.list` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ApprovalListResult {
    /// 当前待审批与近期审批记录。
    pub approvals: Vec<ApprovalRequest>,
}

/// `permission.explain` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PermissionExplainParams {
    /// 会话标识，用于解析项目/模式/画像/会话作用域。
    pub session_id: String,
    /// 待解释的工具名称。
    pub tool_name: String,
    /// 待解释的工具参数 JSON。
    pub arguments: serde_json::Value,
}

/// `permission.explain` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PermissionExplainResult {
    /// 处置动作：allow/ask/deny。
    pub action: String,
    /// 人类可读原因。
    pub reason: String,
    /// 命中的规则标识。
    pub matched_rule: Option<String>,
    /// 工具默认风险等级。
    pub risk: ApprovalRisk,
}

/// 只追加的上下文压缩记录。
///
/// 原始历史不会被删除。重建上下文时使用 `summary` 替换被压缩片段，
/// 并从保留边界开始保留后续消息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Compaction {
    /// 对被压缩历史片段的模型摘要。
    pub summary: String,
    /// 第一条保留的消息标识；不保留旧消息时为 `None`。
    pub first_kept_message_id: Option<String>,
    /// 压缩前估算的 token 数。
    pub tokens_before: u64,
    /// 压缩边界处冻结的 system prompt 与工具声明快照。
    pub system_snapshot: Option<Value>,
}

/// 将工具调用绑定到所属 run 与参数摘要的单次授权。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ToolTicket {
    /// 只能消费一次的唯一 ticket 标识。
    pub id: String,
    /// 拥有该调用的 Agent run。
    pub run_id: String,
    /// 该调用在本轮中的零基提案序号。
    pub call_index: u32,
    /// 本 ticket 授权的工具名。
    pub tool_name: String,
    /// 规范化参数的摘要，用于防止审批后被替换参数。
    pub arguments_digest: String,
    /// 签发时间，UTC Unix 毫秒。
    pub issued_at_ms: u64,
}
