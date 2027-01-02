//! 用户显式 Shell 模式 RPC DTO。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `session.shell` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionShellParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// 调用方当前持有的 controller 租约 epoch。
    pub lease_epoch: u64,
    /// 客户端生成的稳定 Shell 标识，用于取消与事件关联。
    pub shell_id: String,
    /// 待执行命令字符串。
    pub command: String,
}

/// 用户 Shell 最终状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SessionShellStatus {
    /// 命令成功完成。
    Completed,
    /// 命令失败、被策略拒绝或执行环境失败。
    Failed,
    /// 命令被用户取消。
    Cancelled,
}

/// `session.shell` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionShellResult {
    /// Shell 标识。
    pub shell_id: String,
    /// 最终状态。
    pub status: SessionShellStatus,
    /// 经工具结果治理后的输出文本。
    pub output: String,
}

/// `session.shell.cancel` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionShellCancelParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// 调用方当前持有的 controller 租约 epoch。
    pub lease_epoch: u64,
    /// 目标 Shell 标识。
    pub shell_id: String,
}

/// `session.shell.cancel` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionShellCancelResult {
    /// 是否找到运行中的 Shell 并发送取消信号。
    pub cancel_requested: bool,
}
