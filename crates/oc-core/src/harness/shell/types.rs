//! 用户 Shell 请求、结果与稳定状态。

/// 一次用户显式 Shell 执行请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserShellRequest {
    /// 目标会话。
    pub session_id: String,
    /// 客户端生成的稳定 Shell 标识，用于取消与事件关联。
    pub shell_id: String,
    /// 待执行命令字符串（由配置的终端 shell 解析）。
    pub command: String,
    /// controller 租约 epoch；审批绑定必须使用该值。
    pub lease_epoch: u64,
}

/// 用户 Shell 最终状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserShellStatus {
    /// 命令成功完成。
    Completed,
    /// 命令失败、被策略拒绝或执行环境失败。
    Failed,
    /// 命令被用户取消。
    Cancelled,
}

impl UserShellStatus {
    /// 转换为协议稳定字符串。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

/// 用户 Shell 执行结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserShellResult {
    /// Shell 标识。
    pub shell_id: String,
    /// 最终状态。
    pub status: UserShellStatus,
    /// 经工具结果治理后的输出文本（可能已截断）。
    pub output: String,
}
