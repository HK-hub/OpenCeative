//! 审批请求绑定信息与审批错误。

use oc_protocol::ApprovalRisk;

/// 默认审批有效期：10 分钟。
pub const DEFAULT_APPROVAL_TTL_MS: u64 = 10 * 60 * 1_000;

/// 审批归属范围：`session_id` 是承载审批提示与 controller 校验的会话，
/// 可选 `origin_label` 标识实际发起工具调用的队友/代理。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalScope {
    /// 承载审批展示与解析权限的会话标识（队友审批冒泡时为 lead 会话）。
    pub session_id: String,
    /// 发起审批的代理展示标签（例如 teammate 名称）。
    pub origin_label: Option<String>,
}

/// 发送给审批网关的提示与绑定信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalPrompt {
    /// 唯一审批请求标识。
    pub id: String,
    /// 所属会话。
    pub session_id: String,
    /// 所属 Agent run。
    pub run_id: String,
    /// 关联的 Provider 工具调用标识。
    pub tool_call_id: String,
    /// 工具名称。
    pub tool_name: String,
    /// 风险等级。
    pub risk: ApprovalRisk,
    /// 供人阅读的审批摘要。
    pub summary: String,
    /// 工具调用序号，用于绑定单次调用。
    pub call_index: u32,
    /// 规范化参数摘要（SHA-256 hex）。
    pub arguments_digest: String,
    /// 审批发起时会话的 controller 租约 epoch。
    pub controller_epoch: Option<u64>,
    /// 过期时间，UTC Unix 毫秒；`None` 表示不过期。
    pub expires_at_ms: Option<u64>,
}

/// 审批网关错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ApprovalError {
    /// 等待审批期间运行被取消。
    #[error("审批等待已取消")]
    Cancelled,
    /// 审批通道已关闭或请求失效。
    #[error("审批请求已关闭或失效")]
    Closed,
    /// 审批已超过有效期。
    #[error("审批请求已过期")]
    Expired,
}
