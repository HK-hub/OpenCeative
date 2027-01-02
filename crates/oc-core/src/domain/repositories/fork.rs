//! 会话分叉仓储计划：在单一事务内复制活动消息链、待办、worktree 与基线检查点。

use oc_protocol::{
    CheckpointWorkspaceStatus, MessageAttachment, MessageReasoningBlock, MessageRole, TodoItem,
    ToolCallSpec, WorktreeRef,
};

/// 待复制到目标会话的源消息快照。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForkMessageCopy {
    /// 消息角色。
    pub role: MessageRole,
    /// 文本内容。
    pub content: String,
    /// 附件。
    pub attachments: Vec<MessageAttachment>,
    /// reasoning 块。
    pub reasoning: Vec<MessageReasoningBlock>,
    /// 助手工具调用。
    pub tool_calls: Vec<ToolCallSpec>,
    /// 工具结果关联调用 ID。
    pub tool_call_id: Option<String>,
    /// 原始创建时间（UTC Unix 毫秒）。
    pub created_at_ms: u64,
}

/// 分叉基线检查点计划。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForkCheckpointPlan {
    /// 工作区快照后端；无可用快照时为 `None`。
    pub workspace_backend: Option<String>,
    /// 共享工作区快照引用。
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

/// 单个会话分叉的数据库复制计划。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForkSessionPlan {
    /// 目标会话 ID（调用方生成）。
    pub target_session_id: String,
    /// 直接源会话 ID。
    pub source_session_id: String,
    /// 所属项目。
    pub project_id: String,
    /// 目标标题。
    pub title: String,
    /// 目标模式。
    pub mode: String,
    /// 目标 Agent Profile。
    pub agent_profile: Option<String>,
    /// 目标工作目录。
    pub cwd: String,
    /// 继承自源会话的附加授权目录（已规范化并剔除目标 cwd）。
    pub additional_dirs: Vec<String>,
    /// 目标共享或新建的 worktree 绑定。
    pub worktree: Option<WorktreeRef>,
    /// 按活动链顺序复制的消息快照。
    pub messages: Vec<ForkMessageCopy>,
    /// 源边界最后包含的消息 ID；仓储据此映射目标血缘消息 ID。
    pub boundary_head_source_message_id: Option<String>,
    /// 事件中的边界类型文本。
    pub boundary_kind: String,
    /// 事件中的工作区模式文本。
    pub workspace_mode: String,
    /// 复制后的待办。
    pub todos: Vec<TodoItem>,
    /// fork_base 检查点计划。
    pub checkpoint: ForkCheckpointPlan,
    /// 分叉时间（UTC Unix 毫秒）。
    pub forked_at_ms: u64,
}
