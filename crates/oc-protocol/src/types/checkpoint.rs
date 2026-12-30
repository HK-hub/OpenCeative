//! 会话检查点（Checkpoint）协议 DTO：摘要、预览、创建、恢复与删除。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// 检查点类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CheckpointKind {
    /// turn 开始前自动捕获。
    AutoTurn,
    /// 用户手动创建。
    Manual,
    /// 恢复工作区前自动生成的安全快照。
    SafetyRestore,
    /// 会话分叉时生成的基线检查点。
    ForkBase,
}

impl CheckpointKind {
    /// 数据库与事件使用的稳定字符串。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AutoTurn => "auto_turn",
            Self::Manual => "manual",
            Self::SafetyRestore => "safety_restore",
            Self::ForkBase => "fork_base",
        }
    }

    /// 从稳定字符串解析。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "auto_turn" => Some(Self::AutoTurn),
            "manual" => Some(Self::Manual),
            "safety_restore" => Some(Self::SafetyRestore),
            "fork_base" => Some(Self::ForkBase),
            _ => None,
        }
    }
}

/// 检查点工作区快照状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CheckpointWorkspaceStatus {
    /// 已成功生成工作区快照。
    Captured,
    /// 因预算、宽目录或策略跳过工作区快照。
    Skipped,
    /// 当前后端不支持工作区快照。
    Unsupported,
    /// 工作区快照失败。
    Failed,
}

impl CheckpointWorkspaceStatus {
    /// 数据库与事件使用的稳定字符串。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Captured => "captured",
            Self::Skipped => "skipped",
            Self::Unsupported => "unsupported",
            Self::Failed => "failed",
        }
    }

    /// 从稳定字符串解析。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "captured" => Some(Self::Captured),
            "skipped" => Some(Self::Skipped),
            "unsupported" => Some(Self::Unsupported),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

/// 检查点摘要；列表与事件只暴露元数据，不暴露待办正文或文件内容。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CheckpointSummary {
    /// 检查点标识。
    pub id: String,
    /// 所属会话。
    pub session_id: String,
    /// 会话内从 1 递增的序号。
    pub ordinal: u64,
    /// 检查点类型。
    pub kind: CheckpointKind,
    /// 可选用户标签。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// 自动检查点关联的 run。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    /// 自动检查点关联的 turn。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// 恢复时作为活动头的消息；`None` 表示空对话。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_message_id: Option<String>,
    /// 工作区快照后端标识。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_backend: Option<String>,
    /// 工作区快照不透明引用。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_ref: Option<String>,
    /// 工作区快照状态。
    pub workspace_status: CheckpointWorkspaceStatus,
    /// 快照文件数。
    pub file_count: u64,
    /// 快照总字节数。
    pub total_bytes: u64,
    /// safety/fork_base 来源检查点。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_checkpoint_id: Option<String>,
    /// 创建时间（UTC Unix 毫秒）。
    pub created_at_ms: u64,
}

/// 工作区预览中的文件变更类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CheckpointFileChangeKind {
    /// 恢复将新增文件。
    Added,
    /// 恢复将修改文件。
    Modified,
    /// 恢复将删除文件。
    Deleted,
}

/// 工作区预览中的单个文件变更。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CheckpointFileChange {
    /// 相对工作区路径。
    pub path: String,
    /// 变更类型。
    pub kind: CheckpointFileChangeKind,
    /// 变更文件字节数；删除时为 0。
    pub bytes: u64,
}

/// 检查点预览；只读，不修改任何状态。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CheckpointPreview {
    /// 目标检查点摘要。
    pub checkpoint: CheckpointSummary,
    /// 恢复对话时将移出当前活动链的消息数。
    pub messages_to_hide: u64,
    /// 工作区是否可与当前目录比较。
    pub workspace_available: bool,
    /// 恢复工作区将发生的文件变更。
    pub files: Vec<CheckpointFileChange>,
    /// 当前待办是否与检查点快照不同。
    pub todos_changed: bool,
}

/// `session.checkpoint.create` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CheckpointCreateParams {
    /// 目标会话。
    pub session_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// controller 租约 epoch。
    pub lease_epoch: u64,
    /// 可选标签。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// `session.checkpoint.create` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CheckpointCreateResult {
    /// 新创建的检查点。
    pub checkpoint: CheckpointSummary,
}

/// `session.checkpoint.list` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CheckpointListParams {
    /// 目标会话。
    pub session_id: String,
}

/// `session.checkpoint.list` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CheckpointListResult {
    /// 按序号/创建时间倒序排列的检查点。
    pub checkpoints: Vec<CheckpointSummary>,
}

/// `session.checkpoint.preview` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CheckpointPreviewParams {
    /// 目标会话。
    pub session_id: String,
    /// 目标检查点。
    pub checkpoint_id: String,
}

/// `session.checkpoint.restore` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CheckpointRestoreParams {
    /// 目标会话。
    pub session_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// controller 租约 epoch。
    pub lease_epoch: u64,
    /// 要恢复的检查点。
    pub checkpoint_id: String,
    /// 是否恢复对话时间线；省略默认 `true`。
    #[serde(default = "default_true")]
    pub restore_conversation: bool,
    /// 是否恢复工作区文件；省略默认 `true`。
    #[serde(default = "default_true")]
    pub restore_workspace: bool,
    /// 是否恢复待办；省略默认 `true`。
    #[serde(default = "default_true")]
    pub restore_todos: bool,
}

/// `session.checkpoint.restore` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CheckpointRestoreResult {
    /// 恢复到的检查点。
    pub checkpoint: CheckpointSummary,
    /// 工作区恢复前生成的安全检查点。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub safety_checkpoint_id: Option<String>,
    /// 是否恢复了对话。
    pub restore_conversation: bool,
    /// 是否恢复了工作区。
    pub restore_workspace: bool,
    /// 是否恢复了待办。
    pub restore_todos: bool,
    /// 恢复后的活动头消息；空对话为 `None`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_head_message_id: Option<String>,
    /// 工作区恢复状态；未恢复工作区时为 `None`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_restore_status: Option<CheckpointWorkspaceStatus>,
    /// 本次工作区恢复的文件变更数。
    pub changed_files: u64,
    /// 本次工作区恢复的删除数。
    pub deleted_files: u64,
    /// 本次工作区恢复因不可恢复而跳过的路径数。
    pub skipped_files: u64,
}

/// `session.checkpoint.delete` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CheckpointDeleteParams {
    /// 目标会话。
    pub session_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// controller 租约 epoch。
    pub lease_epoch: u64,
    /// 检查点标识。
    pub checkpoint_id: String,
}

/// `session.checkpoint.delete` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CheckpointDeleteResult {
    /// 是否删除。
    pub deleted: bool,
}

const fn default_true() -> bool {
    true
}
