//! 会话检查点与恢复操作日志仓储端口。

use oc_protocol::{CheckpointKind, CheckpointSummary, CheckpointWorkspaceStatus};

use super::RepoFuture;
use crate::domain::error::StoreError;

/// 检查点完整记录（含待办快照正文，仅领域层使用）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckpointRecord {
    /// 检查点标识。
    pub id: String,
    /// 所属会话。
    pub session_id: String,
    /// 会话内从 1 递增的序号。
    pub ordinal: u64,
    /// 检查点类型。
    pub kind: CheckpointKind,
    /// 可选标签。
    pub label: Option<String>,
    /// 自动检查点关联的 run。
    pub run_id: Option<String>,
    /// 自动检查点关联的 turn。
    pub turn_id: Option<String>,
    /// 活动时间线锚点消息；空对话为 `None`。
    pub anchor_message_id: Option<String>,
    /// 工作区快照后端。
    pub workspace_backend: Option<String>,
    /// 工作区快照不透明引用。
    pub workspace_ref: Option<String>,
    /// 工作区快照状态。
    pub workspace_status: CheckpointWorkspaceStatus,
    /// 快照文件数。
    pub file_count: u64,
    /// 快照总字节数。
    pub total_bytes: u64,
    /// 待办快照 JSON。
    pub todos_json: String,
    /// 来源检查点。
    pub origin_checkpoint_id: Option<String>,
    /// 创建时间（UTC Unix 毫秒）。
    pub created_at_ms: u64,
}

impl CheckpointRecord {
    /// 转换为协议摘要；不暴露待办正文。
    pub fn to_summary(&self) -> CheckpointSummary {
        CheckpointSummary {
            id: self.id.clone(),
            session_id: self.session_id.clone(),
            ordinal: self.ordinal,
            kind: self.kind,
            label: self.label.clone(),
            run_id: self.run_id.clone(),
            turn_id: self.turn_id.clone(),
            anchor_message_id: self.anchor_message_id.clone(),
            workspace_backend: self.workspace_backend.clone(),
            workspace_ref: self.workspace_ref.clone(),
            workspace_status: self.workspace_status,
            file_count: self.file_count,
            total_bytes: self.total_bytes,
            origin_checkpoint_id: self.origin_checkpoint_id.clone(),
            created_at_ms: self.created_at_ms,
        }
    }
}

/// 创建检查点的输入；序号由仓储在事务内分配。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckpointDraft {
    /// 检查点标识（由调用方注入）。
    pub id: String,
    /// 所属会话。
    pub session_id: String,
    /// 检查点类型。
    pub kind: CheckpointKind,
    /// 可选标签。
    pub label: Option<String>,
    /// 自动检查点关联的 run。
    pub run_id: Option<String>,
    /// 自动检查点关联的 turn。
    pub turn_id: Option<String>,
    /// 活动时间线锚点。
    pub anchor_message_id: Option<String>,
    /// 工作区快照后端。
    pub workspace_backend: Option<String>,
    /// 工作区快照引用。
    pub workspace_ref: Option<String>,
    /// 工作区快照状态。
    pub workspace_status: CheckpointWorkspaceStatus,
    /// 快照文件数。
    pub file_count: u64,
    /// 快照总字节数。
    pub total_bytes: u64,
    /// 待办快照 JSON。
    pub todos_json: String,
    /// 来源检查点。
    pub origin_checkpoint_id: Option<String>,
    /// 创建时间（UTC Unix 毫秒）。
    pub created_at_ms: u64,
}

/// 恢复操作状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckpointRestoreStatus {
    /// 已记录操作，尚未修改工作区。
    Prepared,
    /// 工作区已恢复，等待提交时间线/待办。
    WorkspaceRestored,
    /// 恢复全部提交完成。
    Committed,
    /// 恢复失败。
    Failed,
    /// 进程重启时发现未完成恢复。
    Interrupted,
}

impl CheckpointRestoreStatus {
    /// 数据库稳定字符串。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Prepared => "prepared",
            Self::WorkspaceRestored => "workspace_restored",
            Self::Committed => "committed",
            Self::Failed => "failed",
            Self::Interrupted => "interrupted",
        }
    }

    /// 从数据库字符串解析。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "prepared" => Some(Self::Prepared),
            "workspace_restored" => Some(Self::WorkspaceRestored),
            "committed" => Some(Self::Committed),
            "failed" => Some(Self::Failed),
            "interrupted" => Some(Self::Interrupted),
            _ => None,
        }
    }

    /// 是否为尚未收尾的恢复操作。
    pub const fn is_incomplete(self) -> bool {
        matches!(self, Self::Prepared | Self::WorkspaceRestored)
    }
}

/// 检查点恢复操作记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckpointRestoreRecord {
    /// 操作标识。
    pub id: String,
    /// 所属会话。
    pub session_id: String,
    /// 目标检查点。
    pub checkpoint_id: String,
    /// 恢复工作区前的安全快照。
    pub safety_checkpoint_id: Option<String>,
    /// 是否恢复对话。
    pub restore_conversation: bool,
    /// 是否恢复工作区。
    pub restore_workspace: bool,
    /// 是否恢复待办。
    pub restore_todos: bool,
    /// 恢复前活动头。
    pub previous_head_message_id: Option<String>,
    /// 当前状态。
    pub status: CheckpointRestoreStatus,
    /// 稳定错误码。
    pub error_code: Option<String>,
    /// 创建时间（UTC Unix 毫秒）。
    pub created_at_ms: u64,
    /// 最近更新时间（UTC Unix 毫秒）。
    pub updated_at_ms: u64,
}

/// 创建恢复操作日志的输入。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckpointRestoreDraft {
    /// 操作标识。
    pub id: String,
    /// 所属会话。
    pub session_id: String,
    /// 目标检查点。
    pub checkpoint_id: String,
    /// 安全快照。
    pub safety_checkpoint_id: Option<String>,
    /// 是否恢复对话。
    pub restore_conversation: bool,
    /// 是否恢复工作区。
    pub restore_workspace: bool,
    /// 是否恢复待办。
    pub restore_todos: bool,
    /// 恢复前活动头。
    pub previous_head_message_id: Option<String>,
    /// 创建时间（UTC Unix 毫秒）。
    pub created_at_ms: u64,
}

/// 会话检查点仓储端口。
pub trait SessionCheckpointRepository: Send + Sync {
    /// 在事务内分配序号并创建检查点。
    fn create(
        &self,
        draft: CheckpointDraft,
    ) -> RepoFuture<'_, Result<CheckpointRecord, StoreError>>;
    /// 读取指定会话的检查点。
    fn get(
        &self,
        session_id: &str,
        checkpoint_id: &str,
    ) -> RepoFuture<'_, Result<Option<CheckpointRecord>, StoreError>>;
    /// 按序号/创建时间倒序列出会话检查点。
    fn list(&self, session_id: &str) -> RepoFuture<'_, Result<Vec<CheckpointRecord>, StoreError>>;
    /// 删除检查点；返回是否存在并删除。
    fn delete(
        &self,
        session_id: &str,
        checkpoint_id: &str,
    ) -> RepoFuture<'_, Result<bool, StoreError>>;
    /// 查找锚点匹配且工作区状态在允许集合中的最新检查点。
    fn latest_for_anchor(
        &self,
        session_id: &str,
        anchor_message_id: Option<&str>,
        workspace_statuses: &[CheckpointWorkspaceStatus],
    ) -> RepoFuture<'_, Result<Option<CheckpointRecord>, StoreError>>;
    /// 检查点是否被未完成恢复引用。
    fn referenced_by_incomplete_restore(
        &self,
        session_id: &str,
        checkpoint_id: &str,
    ) -> RepoFuture<'_, Result<bool, StoreError>>;
    /// 保留最近 `keep` 个检查点，优先淘汰最旧自动检查点；返回被删除 ID。
    fn prune(
        &self,
        session_id: &str,
        keep: usize,
        protected: &[String],
    ) -> RepoFuture<'_, Result<Vec<String>, StoreError>>;
    /// 创建恢复操作记录。
    fn create_restore(
        &self,
        draft: CheckpointRestoreDraft,
    ) -> RepoFuture<'_, Result<CheckpointRestoreRecord, StoreError>>;
    /// 更新恢复操作状态。
    fn update_restore_status(
        &self,
        id: &str,
        status: CheckpointRestoreStatus,
        error_code: Option<&str>,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<(), StoreError>>;
    /// 读取恢复操作记录。
    fn get_restore(
        &self,
        id: &str,
    ) -> RepoFuture<'_, Result<Option<CheckpointRestoreRecord>, StoreError>>;
    /// 列出所有未完成的恢复操作。
    fn list_incomplete_restores(
        &self,
    ) -> RepoFuture<'_, Result<Vec<CheckpointRestoreRecord>, StoreError>>;
}
