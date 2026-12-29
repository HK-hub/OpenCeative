//! Turn 生命周期、审批响应与手动压缩 RPC DTO。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::agent::MessageAttachment;
use super::tool::ApprovalDecision;

/// `turn.start` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TurnStartParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// 调用方当前持有的 controller 租约 epoch。
    pub lease_epoch: u64,
    /// 用户输入提示词。
    pub prompt: String,
    /// 可选的图片/文件附件；图片受模型视觉能力约束。
    #[serde(default)]
    pub attachments: Vec<MessageAttachment>,
}

/// Turn 的最终状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TurnResultStatus {
    /// 正常完成。
    Completed,
    /// 被取消。
    Cancelled,
}

/// `turn.start` 成功返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TurnStartResult {
    /// 本次 Agent run 标识。
    pub run_id: String,
    /// 所属 turn 标识。
    pub turn_id: String,
    /// Turn 最终状态。
    pub status: TurnResultStatus,
    /// 助手最终回复；取消时为空字符串。
    pub final_response: String,
    /// 本次 run 消耗的模型调用次数。
    pub model_calls: u32,
}

/// `turn.submit` 成功返回的异步 turn 句柄。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TurnSubmitResult {
    /// 本次 Agent run 标识。
    pub run_id: String,
    /// 所属 turn 标识。
    pub turn_id: String,
}

/// `turn.cancel` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TurnCancelParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// 调用方当前持有的 controller 租约 epoch。
    pub lease_epoch: u64,
}

/// `turn.cancel` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TurnCancelResult {
    /// 是否存在运行中的 turn 并已发送取消信号。
    pub cancel_requested: bool,
}

/// `approval.respond` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ApprovalRespondParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 审批请求标识。
    pub approval_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// 调用方当前持有的 controller 租约 epoch。
    pub lease_epoch: u64,
    /// 审批决定。
    pub decision: ApprovalDecision,
}

/// `approval.respond` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ApprovalRespondResult {
    /// 是否成功找到并解决待审批请求。
    pub resolved: bool,
}

/// `session.compact` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionCompactParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// 调用方当前持有的 controller 租约 epoch。
    pub lease_epoch: u64,
    /// 可选压缩指引，例如重点关注的文件或任务。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
}

/// `session.compact` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionCompactResult {
    /// 是否实际生成了压缩摘要。
    pub compacted: bool,
    /// 新摘要文本；未压缩时为空字符串。
    pub summary: String,
    /// 压缩前估算的上下文 token 数。
    pub tokens_before: u64,
    /// 保留消息段的起始消息标识。
    pub first_kept_message_id: Option<String>,
}
