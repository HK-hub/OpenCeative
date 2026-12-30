//! 检查点值对象与端口请求/响应类型。

use std::path::PathBuf;

use oc_protocol::TodoItem;

use super::settings::CheckpointSettings;
use crate::domain::repositories::CheckpointRecord;

/// 默认 Git 影子快照后端标识。
pub const GIT_SHADOW_BACKEND_ID: &str = "git-shadow-v1";
/// 检查点标签最大字符数。
pub const MAX_CHECKPOINT_LABEL_CHARS: usize = 200;
/// 检查点恢复暂停 Goal 的稳定原因码。
pub const REASON_CHECKPOINT_RESTORED: &str = "checkpoint_restored";
/// 恢复操作中断错误码。
pub const ERROR_CODE_INTERRUPTED: &str = "interrupted";

/// 工作区快照不透明引用。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotRef {
    /// 后端标识。
    pub backend: String,
    /// 后端不透明 ID（Git tree ID）。
    pub id: String,
}

/// 工作区差异类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotChangeKind {
    /// 目标快照新增文件。
    Added,
    /// 目标快照修改文件。
    Modified,
    /// 目标快照删除文件。
    Deleted,
}

/// 单个快照文件差异。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotChange {
    /// 相对工作区路径。
    pub path: String,
    /// 变更类型。
    pub kind: SnapshotChangeKind,
    /// 文件字节数；删除时为 0。
    pub bytes: u64,
}

/// 工作区快照捕获结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotCapture {
    /// 快照引用。
    pub reference: SnapshotRef,
    /// 文件数。
    pub file_count: u64,
    /// 总字节数。
    pub total_bytes: u64,
    /// 跳过文件数。
    pub skipped: u64,
}

/// 工作区恢复报告。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SnapshotRestoreReport {
    /// 新增或修改的文件路径。
    pub changed: Vec<String>,
    /// 删除的文件路径。
    pub deleted: Vec<String>,
    /// 无法恢复而跳过的路径。
    pub skipped: Vec<String>,
}

/// 工作区快照预算与过滤策略。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotPolicy {
    /// 是否包含被忽略文件。
    pub include_ignored_files: bool,
    /// 排除 glob。
    pub exclude_globs: Vec<String>,
    /// 最大文件数。
    pub max_files: usize,
    /// 单文件最大字节。
    pub max_file_bytes: u64,
    /// 总字节上限。
    pub max_total_bytes: u64,
    /// 操作超时毫秒。
    pub operation_timeout_ms: u64,
}

impl SnapshotPolicy {
    /// 从配置构造快照策略。
    pub fn from_settings(settings: &CheckpointSettings) -> Self {
        Self {
            include_ignored_files: settings.include_ignored_files,
            exclude_globs: settings.exclude_globs.clone(),
            max_files: settings.max_files,
            max_file_bytes: settings.max_file_bytes,
            max_total_bytes: settings.max_total_bytes,
            operation_timeout_ms: settings.operation_timeout_ms,
        }
    }
}

/// 工作区恢复策略。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestorePolicy {
    /// 用于计算删除范围的忽略规则。
    pub include_ignored_files: bool,
    /// 排除 glob。
    pub exclude_globs: Vec<String>,
    /// 操作超时毫秒。
    pub operation_timeout_ms: u64,
}

impl RestorePolicy {
    /// 从配置构造恢复策略。
    pub fn from_settings(settings: &CheckpointSettings) -> Self {
        Self {
            include_ignored_files: settings.include_ignored_files,
            exclude_globs: settings.exclude_globs.clone(),
            operation_timeout_ms: settings.operation_timeout_ms,
        }
    }
}

/// turn 开始前自动检查点的捕获上下文。
#[derive(Debug, Clone)]
pub struct TurnCheckpointContext {
    /// 所属会话。
    pub session_id: String,
    /// 所属 run。
    pub run_id: String,
    /// 所属 turn。
    pub turn_id: String,
    /// 生效工作目录。
    pub cwd: PathBuf,
    /// 当前活动头。
    pub head_message_id: Option<String>,
    /// 当前待办快照。
    pub todos: Vec<TodoItem>,
    /// 检查点设置。
    pub settings: CheckpointSettings,
}

/// 恢复检查点请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreCheckpointRequest {
    /// 目标会话。
    pub session_id: String,
    /// 目标检查点。
    pub checkpoint_id: String,
    /// 是否恢复对话。
    pub restore_conversation: bool,
    /// 是否恢复工作区。
    pub restore_workspace: bool,
    /// 是否恢复待办。
    pub restore_todos: bool,
}

/// 检查点恢复结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckpointRestoreOutcome {
    /// 恢复到的检查点。
    pub checkpoint: CheckpointRecord,
    /// 安全检查点 ID。
    pub safety_checkpoint_id: Option<String>,
    /// 是否恢复对话。
    pub restore_conversation: bool,
    /// 是否恢复工作区。
    pub restore_workspace: bool,
    /// 是否恢复待办。
    pub restore_todos: bool,
    /// 恢复后的活动头。
    pub new_head_message_id: Option<String>,
    /// 工作区恢复状态。
    pub workspace_restore_status: Option<oc_protocol::CheckpointWorkspaceStatus>,
    /// 工作区变更文件数。
    pub changed_files: u64,
    /// 工作区删除文件数。
    pub deleted_files: u64,
    /// 无法恢复而跳过的路径数。
    pub skipped_files: u64,
}
