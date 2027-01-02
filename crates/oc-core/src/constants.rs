//! Core 的领域常量与稳定键名。
//!
//! 协议方法/能力常量来自 `oc-protocol`；本模块只存放 Core 自身的不变量
//! 与策略默认值，避免在 SQL、事件与 RPC 中散落魔法字符串。

use oc_protocol::capabilities;

/// 查询事件时未显式指定 `limit` 使用的默认分页大小。
pub const DEFAULT_EVENT_PAGE_LIMIT: u32 = 100;

/// 单次事件查询允许的最大分页大小。
pub const MAX_EVENT_PAGE_LIMIT: u32 = 1_000;

/// v1 不提供 OS 级沙箱，健康检查必须如实暴露该状态。
pub const OS_SANDBOX_AVAILABLE: bool = false;

/// Core 在握手阶段声明支持的能力列表。
pub const SUPPORTED_CAPABILITIES: [&str; 19] = [
    capabilities::EVENTS_CURSOR,
    capabilities::CONTROLLER_LEASE,
    capabilities::PROJECT_MANAGE,
    capabilities::SESSION_MANAGE,
    capabilities::AGENT_TURN,
    capabilities::TOOL_APPROVAL,
    capabilities::TOOL_QUESTION,
    capabilities::CONTEXT_COMPACTION,
    capabilities::CONFIG_MANAGE,
    capabilities::COST_LEDGER,
    capabilities::GOAL_MANAGE,
    capabilities::WORKSPACE_SEARCH,
    capabilities::WORKSPACE_GIT_DIFF,
    capabilities::TERMINAL_SESSIONS,
    capabilities::EVENT_TRIGGER_MANAGE,
    capabilities::TEAM_ROSTER,
    capabilities::WORKTREE_LIST,
    capabilities::SESSION_SHELL,
    capabilities::SESSION_BTW,
];

pub(crate) mod event_kind {
    pub(crate) const SESSION_CREATED: &str = "session_created";
    pub(crate) const SESSION_UPDATED: &str = "session_updated";
    pub(crate) const CONTROLLER_CLAIMED: &str = "controller_claimed";
    pub(crate) const CONTROLLER_RELEASED: &str = "controller_released";
    pub(crate) const CONTROLLER_TRANSFERRED: &str = "controller_transferred";
    pub(crate) const TURN_STARTED: &str = "turn_started";
    pub(crate) const STEP_STARTED: &str = "step_started";
    pub(crate) const STEP_ENDED: &str = "step_ended";
    pub(crate) const ASSISTANT_MESSAGE: &str = "assistant_message";
    pub(crate) const TOOL_CALL_STARTED: &str = "tool_call_started";
    pub(crate) const TOOL_CALL_COMPLETED: &str = "tool_call_completed";
    pub(crate) const APPROVAL_REQUESTED: &str = "approval_requested";
    pub(crate) const APPROVAL_RESOLVED: &str = "approval_resolved";
    pub(crate) const TURN_COMPLETED: &str = "turn_completed";
    pub(crate) const TURN_FAILED: &str = "turn_failed";
    pub(crate) const TURN_CANCELLED: &str = "turn_cancelled";
    pub(crate) const CONTEXT_COMPACTED: &str = "context_compacted";
    pub(crate) const RECOVERY_ATTEMPTED: &str = "recovery_attempted";
    pub(crate) const SUBAGENT_STARTED: &str = "subagent_started";
    pub(crate) const SUBAGENT_COMPLETED: &str = "subagent_completed";
    pub(crate) const TODO_UPDATED: &str = "todo_updated";
    pub(crate) const QUESTION_REQUESTED: &str = "question_requested";
    pub(crate) const QUESTION_RESOLVED: &str = "question_resolved";
    pub(crate) const GOAL_UPDATED: &str = "goal_updated";
    pub(crate) const GOAL_CLEARED: &str = "goal_cleared";
    pub(crate) const INBOX_ENQUEUED: &str = "inbox_enqueued";
    pub(crate) const INBOX_UPDATED: &str = "inbox_updated";
    pub(crate) const INBOX_DELIVERED: &str = "inbox_delivered";
    pub(crate) const INBOX_CANCELLED: &str = "inbox_cancelled";
    pub(crate) const INBOX_PAUSED: &str = "inbox_paused";
    pub(crate) const INBOX_RESUMED: &str = "inbox_resumed";
    pub(crate) const CHECKPOINT_CREATED: &str = "checkpoint_created";
    pub(crate) const CHECKPOINT_RESTORED: &str = "checkpoint_restored";
    pub(crate) const CHECKPOINT_DELETED: &str = "checkpoint_deleted";
    pub(crate) const SESSION_ARCHIVED: &str = "session_archived";
    pub(crate) const SESSION_DELETED: &str = "session_deleted";
}

pub(crate) mod goal_action {
    pub(crate) const CREATED: &str = "created";
    pub(crate) const REPLACED: &str = "replaced";
    pub(crate) const UPDATED: &str = "updated";
    pub(crate) const CLEARED: &str = "cleared";
}

pub(crate) mod event_payload {
    pub(crate) const TITLE: &str = "title";
    pub(crate) const CWD: &str = "cwd";
    pub(crate) const ARCHIVED: &str = "archived";
    pub(crate) const DELETED: &str = "deleted";
    pub(crate) const CLIENT_ID: &str = "client_id";
    pub(crate) const LEASE_EPOCH: &str = "lease_epoch";
    pub(crate) const FROM_CLIENT_ID: &str = "from_client_id";
    pub(crate) const TO_CLIENT_ID: &str = "to_client_id";
    pub(crate) const RUN_ID: &str = "run_id";
    pub(crate) const TURN_ID: &str = "turn_id";
    pub(crate) const REASON: &str = "reason";
    pub(crate) const CONTENT: &str = "content";
    pub(crate) const MODEL_CALLS: &str = "model_calls";
    pub(crate) const TOOL_CALL_ID: &str = "tool_call_id";
    pub(crate) const TOOL_NAME: &str = "tool_name";
    pub(crate) const ITEM_ID: &str = "item_id";
    pub(crate) const DELIVERY: &str = "delivery";
    pub(crate) const PRIORITY: &str = "priority";
    pub(crate) const POSITION: &str = "position";
    pub(crate) const CLIENT_REQUEST_ID: &str = "client_request_id";
    pub(crate) const ORDER: &str = "order";
    pub(crate) const ACTION: &str = "action";
    pub(crate) const PENDING_COUNT: &str = "pending_count";
    pub(crate) const MESSAGE_ID: &str = "message_id";
    pub(crate) const CHECKPOINT_ID: &str = "checkpoint_id";
    pub(crate) const KIND: &str = "kind";
    pub(crate) const SAFETY_CHECKPOINT_ID: &str = "safety_checkpoint_id";
    pub(crate) const ORDINAL: &str = "ordinal";
    pub(crate) const ANCHOR_MESSAGE_ID: &str = "anchor_message_id";
    pub(crate) const WORKSPACE_STATUS: &str = "workspace_status";
    pub(crate) const RESTORE_CONVERSATION: &str = "restore_conversation";
    pub(crate) const RESTORE_WORKSPACE: &str = "restore_workspace";
    pub(crate) const RESTORE_TODOS: &str = "restore_todos";
    pub(crate) const NEW_HEAD_MESSAGE_ID: &str = "new_head_message_id";
    pub(crate) const WORKSPACE_RESTORE_STATUS: &str = "workspace_restore_status";
    pub(crate) const CHANGED_FILES: &str = "changed_files";
    pub(crate) const DELETED_FILES: &str = "deleted_files";
    pub(crate) const STATUS: &str = "status";
    pub(crate) const APPROVAL_ID: &str = "approval_id";
    pub(crate) const ORIGIN_SESSION_ID: &str = "origin_session_id";
    pub(crate) const ORIGIN_LABEL: &str = "origin_label";
    pub(crate) const RISK: &str = "risk";
    pub(crate) const SUMMARY: &str = "summary";
    pub(crate) const DECISION: &str = "decision";
    pub(crate) const COMPACTION_ID: &str = "compaction_id";
    pub(crate) const COMPACTION_TRIGGER: &str = "trigger";
    pub(crate) const FIRST_KEPT_MESSAGE_ID: &str = "first_kept_message_id";
    pub(crate) const TOKENS_BEFORE: &str = "tokens_before";
    pub(crate) const CALL_INDEX: &str = "call_index";
    pub(crate) const ARGUMENTS_DIGEST: &str = "arguments_digest";
    pub(crate) const RECOVERY_ACTION: &str = "action";
    pub(crate) const RECOVERY_ATTEMPT: &str = "attempt";
    pub(crate) const RECOVERY_MODEL: &str = "model";
    pub(crate) const MODEL: &str = "model";
    pub(crate) const MODEL_SOURCE: &str = "model_source";
    pub(crate) const PARENT_MODEL: &str = "parent_model";
    pub(crate) const PARENT_SESSION_ID: &str = "parent_session_id";
    pub(crate) const DELEGATION_DEPTH: &str = "delegation_depth";
    pub(crate) const SUBAGENT_SESSION_ID: &str = "subagent_session_id";
    pub(crate) const SUBAGENT_TYPE: &str = "subagent_type";
    pub(crate) const ISOLATION: &str = "isolation";
    pub(crate) const WORKTREE: &str = "worktree";
    pub(crate) const WORKTREE_PATH: &str = "worktree_path";
    pub(crate) const WORKTREE_BRANCH: &str = "worktree_branch";
    pub(crate) const WORKTREE_RETAINED: &str = "worktree_retained";
    pub(crate) const WORKTREE_DIRTY_FILES: &str = "worktree_dirty_files";
    pub(crate) const WORKTREE_DIRTY_COMMITS: &str = "worktree_dirty_commits";
    pub(crate) const DESCRIPTION: &str = "description";
    pub(crate) const BACKGROUND: &str = "background";
    pub(crate) const MODE: &str = "mode";
    pub(crate) const AGENT_PROFILE: &str = "agent_profile";
    pub(crate) const ITEMS: &str = "items";
    pub(crate) const QUESTION_ID: &str = "question_id";
    pub(crate) const QUESTIONS: &str = "questions";
    pub(crate) const ANSWERS: &str = "answers";
    pub(crate) const SUPPLEMENT: &str = "supplement";
    pub(crate) const EXPIRES_AT_MS: &str = "expires_at_ms";
    pub(crate) const CREATED_AT_MS: &str = "created_at_ms";
    pub(crate) const GOAL: &str = "goal";
    pub(crate) const GOAL_ID: &str = "goal_id";
    pub(crate) const GOAL_ACTION: &str = "action";
    pub(crate) const FORKED_FROM_SESSION_ID: &str = "forked_from_session_id";
    pub(crate) const FORKED_FROM_MESSAGE_ID: &str = "forked_from_message_id";
    pub(crate) const FORK_BOUNDARY: &str = "fork_boundary";
    pub(crate) const FORK_WORKSPACE_MODE: &str = "fork_workspace_mode";
    pub(crate) const ADDITIONAL_DIRS: &str = "additional_dirs";
    pub(crate) const STEP: &str = "step";
    pub(crate) const PROMPT_SHA256: &str = "prompt_sha256";
    pub(crate) const SYSTEM_PROMPT_CHARS: &str = "system_prompt_chars";
    pub(crate) const MESSAGE_COUNT: &str = "message_count";
    pub(crate) const TOOL_COUNT: &str = "tool_count";
    pub(crate) const DEFERRED_TOOL_COUNT: &str = "deferred_tool_count";
    pub(crate) const ESTIMATED_TOKENS: &str = "estimated_tokens";
    pub(crate) const COMPACTION_APPLIED: &str = "compaction_applied";
    pub(crate) const MEMORY_COUNT: &str = "memory_count";
    pub(crate) const SKILL_COUNT: &str = "skill_count";
    pub(crate) const FINISH_REASON: &str = "finish_reason";
    pub(crate) const INPUT_TOKENS: &str = "input_tokens";
    pub(crate) const OUTPUT_TOKENS: &str = "output_tokens";
    pub(crate) const CACHE_READ_TOKENS: &str = "cache_read_tokens";
    pub(crate) const CACHE_WRITE_TOKENS: &str = "cache_write_tokens";
    pub(crate) const TOOL_CALL_COUNT: &str = "tool_call_count";
    pub(crate) const DURATION_MS: &str = "duration_ms";
    pub(crate) const ERROR_CODE: &str = "error_code";
    pub(crate) const OUTCOME: &str = "outcome";
    pub(crate) const ARGUMENTS: &str = "arguments";
    pub(crate) const OUTPUT: &str = "output";
}

pub(crate) mod message_role {
    pub(crate) const SYSTEM: &str = "system";
    pub(crate) const USER: &str = "user";
    pub(crate) const ASSISTANT: &str = "assistant";
    pub(crate) const TOOL: &str = "tool";
}

pub(crate) mod event_status {
    /// 工具调用成功的稳定状态文本；`ToolCallCompleted` 事件与投影共同引用。
    pub(crate) const OK: &str = "ok";
    /// 工具调用已进入执行但结果未知（取消/崩溃/中断）。
    pub(crate) const OUTCOME_UNKNOWN: &str = "outcome_unknown";
    /// 工具调用在开始执行前被中断。
    pub(crate) const NOT_STARTED: &str = "not_started";
}

pub(crate) mod error_message {
    pub(crate) const INVALID_JSON_RPC_VERSION: &str = "只支持 JSON-RPC 2.0";
    pub(crate) const NOT_INITIALIZED: &str = "连接尚未完成 initialize 握手";
    pub(crate) const INVALID_AUTH_TOKEN: &str = "认证失败";
    pub(crate) const PROTOCOL_VERSION_MISMATCH: &str = "客户端与 Core 协议版本不兼容";
    pub(crate) const UNKNOWN_METHOD: &str = "未知方法";
    pub(crate) const INVALID_PARAMS: &str = "请求参数无效";
    pub(crate) const INTERNAL_ERROR: &str = "Core 内部错误";
    pub(crate) const NOT_FOUND: &str = "目标资源不存在";
    pub(crate) const RESULT_SERIALIZATION_FAILED: &str = "结果序列化失败";
    pub(crate) const CONTROLLER_REQUIRED: &str = "调用方不持有有效的 controller 租约";
    pub(crate) const PROVIDER_NOT_CONFIGURED: &str = "尚未配置可用的模型 Provider";
    pub(crate) const PROVIDER_FAILED: &str = "模型 Provider 调用失败";
    pub(crate) const TURN_CONFLICT: &str = "会话已有运行中的 turn";
    pub(crate) const TURN_FAILED: &str = "turn 执行失败";
    pub(crate) const UNSUPPORTED_MODE: &str = "不支持的工作模式";
    pub(crate) const UNSUPPORTED_AGENT_PROFILE: &str = "不支持的 Agent Profile";
}
