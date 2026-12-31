//! 子代理领域类型：类型定义、请求、状态、快照、结果与错误。

use serde::{Deserialize, Serialize};

use crate::domain::error::StoreError;
use crate::harness::model_policy::ModelExecutionPolicy;

/// 默认子代理类型名称。
pub const DEFAULT_SUBAGENT_TYPE: &str = "general-purpose";
/// 子代理任务描述允许的最大字符数。
pub const MAX_SUBAGENT_DESCRIPTION_CHARS: usize = 200;
/// 每个父会话在内存中保留的后台子代理终态条目上限。
pub const MAX_RETAINED_SUBAGENTS_PER_PARENT: usize = 50;
/// 子代理模型覆盖标识最大字符数。
pub const MAX_SUBAGENT_MODEL_CHARS: usize = 256;
/// 隔离模式稳定文本：不隔离。
pub const SUBAGENT_ISOLATION_NONE: &str = "none";
/// 隔离模式稳定文本：临时 Git worktree。
pub const SUBAGENT_ISOLATION_WORKTREE: &str = "worktree";

/// 子代理隔离模式：控制子代理在独立 Git worktree 中运行还是使用父会话工作区。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SubagentIsolation {
    /// 使用父会话工作区（默认）。
    #[default]
    None,
    /// 创建临时 Git worktree 并以其作为生效 cwd。
    Worktree,
}

impl SubagentIsolation {
    /// 稳定文本（事件 payload 与工具参数共用）。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => SUBAGENT_ISOLATION_NONE,
            Self::Worktree => SUBAGENT_ISOLATION_WORKTREE,
        }
    }

    /// 从稳定文本解析；未知值返回 `None`。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            SUBAGENT_ISOLATION_NONE => Some(Self::None),
            SUBAGENT_ISOLATION_WORKTREE => Some(Self::Worktree),
            _ => None,
        }
    }

    /// 是否启用 worktree 隔离。
    pub const fn is_worktree(self) -> bool {
        matches!(self, Self::Worktree)
    }
}

/// 子代理 worktree 结算结果：无改动自动清理，有改动保留。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubagentWorktree {
    /// worktree 名称（slug）。
    pub name: String,
    /// worktree 检出目录绝对路径。
    pub path: String,
    /// worktree 分支名。
    pub branch: String,
    /// 是否因存在改动而保留（`false` 表示无改动已自动清理）。
    pub retained: bool,
    /// 未提交文件数量（含未跟踪文件，仅保留时有效）。
    pub dirty_files: u32,
    /// 领先 base commit 的提交数量（仅保留时有效）。
    pub dirty_commits: u32,
}

/// 子代理类型定义：名称、说明、系统提示词模板与工具白名单。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubagentProfile {
    /// 类型名称（模型通过 `subagent_type` 选择）。
    pub name: String,
    /// 用途说明（展示在工具描述与诊断信息中）。
    pub description: String,
    /// 系统提示词模板正文，支持 `{{workspace}}`/`{{platform}}`/`{{date}}`/`{{identity}}`。
    pub prompt_template: String,
    /// 允许使用的工具名白名单；`None` 表示继承全部工具（仍受委派深度约束）。
    pub allowed_tools: Option<Vec<String>>,
    /// 可选模型覆盖；`None` 表示继承父会话模型。
    pub model: Option<String>,
    /// 可选单子代理模型调用上限；`None` 表示使用全局子代理上限。
    pub max_model_calls: Option<u32>,
}

/// 面向上层与工具描述的 profile 摘要（不暴露提示词正文）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentProfileInfo {
    /// 类型名称。
    pub name: String,
    /// 用途说明。
    pub description: String,
    /// 可选模型覆盖。
    pub model: Option<String>,
}

/// 一次子代理委派请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentRequest {
    /// 创建子代理的父会话。
    pub parent_session_id: String,
    /// 简短任务标签（3-5 个词，用于展示）。
    pub description: String,
    /// 自包含任务说明（子代理看不到父对话历史）。
    pub prompt: String,
    /// 子代理类型名称。
    pub subagent_type: String,
    /// 是否后台运行；`true` 立即返回，`false` 同步等待最终结论。
    pub run_in_background: bool,
    /// 是否将父会话已有消息复制到子会话作为 fork 上下文。
    pub fork_context: bool,
    /// 隔离模式；`Worktree` 时为子代理创建临时 Git worktree。
    pub isolation: SubagentIsolation,
    /// 可选模型覆盖；`None` 表示使用 subagent profile 或父会话模型。
    pub model: Option<String>,
    /// 调用时刻父循环的当前模型与锁定策略；由工具上下文注入。
    pub parent_policy: Option<ModelExecutionPolicy>,
}

/// 一次子代理续聊请求：复用已有子会话历史并追加新任务。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentResumeRequest {
    /// 发起续聊的父会话。
    pub parent_session_id: String,
    /// 要续聊的子代理会话标识。
    pub session_id: String,
    /// 追加给子代理的新任务说明。
    pub prompt: String,
    /// 可选任务标签；省略时使用子会话标题。
    pub description: Option<String>,
    /// 是否后台运行；`true` 立即返回快照并在后台继续。
    pub run_in_background: bool,
    /// 可选模型覆盖；`None` 时使用 profile 或父会话当前模型。
    pub model: Option<String>,
    /// 调用时刻父循环的当前模型与锁定策略；由工具上下文注入。
    pub parent_policy: Option<ModelExecutionPolicy>,
}

/// 子代理运行状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubagentStatus {
    /// 运行中。
    Running,
    /// 正常完成。
    Succeeded,
    /// 执行失败（模型/工具/预算错误）。
    Failed,
    /// 被取消或终止。
    Cancelled,
}

impl SubagentStatus {
    /// 稳定状态文本。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    /// 是否进入终态。
    pub fn is_terminal(self) -> bool {
        !matches!(self, Self::Running)
    }
}

/// 子代理快照（后台登记表与管理工具返回）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentSnapshot {
    /// 父会话标识。
    pub parent_session_id: String,
    /// 子代理会话标识（即子代理 id）。
    pub session_id: String,
    /// 子代理类型名称。
    pub subagent_type: String,
    /// 任务标签。
    pub description: String,
    /// 当前状态。
    pub status: SubagentStatus,
    /// 启动时间（UTC Unix 毫秒）。
    pub started_at_ms: u64,
    /// 进入终态时间（UTC Unix 毫秒）。
    pub finished_at_ms: Option<u64>,
    /// 已消耗模型调用次数。
    pub model_calls: u32,
    /// 成功时的最终结论。
    pub final_response: Option<String>,
    /// 失败/取消时的原因说明。
    pub error: Option<String>,
    /// 本次子代理解析后的生效模型。
    pub model: Option<String>,
    /// 模型选择来源（`request` / `profile` / `inherited_parent`）。
    pub model_source: Option<String>,
    /// 隔离 worktree 结算结果（仅 `isolation=worktree` 的子代理终态时有值）。
    pub worktree: Option<SubagentWorktree>,
}

/// 同步委派的最终结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentOutcome {
    /// 父会话标识。
    pub parent_session_id: String,
    /// 子代理会话标识。
    pub session_id: String,
    /// 子代理 run 标识。
    pub run_id: String,
    /// 子代理 turn 标识。
    pub turn_id: String,
    /// 子代理类型名称。
    pub subagent_type: String,
    /// 子代理最终结论。
    pub final_response: String,
    /// 子代理消耗的模型调用次数。
    pub model_calls: u32,
    /// 隔离 worktree 结算结果（仅 `isolation=worktree` 时）。
    pub worktree: Option<SubagentWorktree>,
}

/// 一次委派的结果：同步完成或后台已启动。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubagentLaunch {
    /// 同步委派已完成并返回最终结果。
    Completed(SubagentOutcome),
    /// 后台委派已启动并返回初始快照。
    Started(SubagentSnapshot),
}

/// 子代理错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SubagentError {
    /// 请求参数无效（空 prompt/description、超长描述等）。
    #[error("子代理请求无效：{0}")]
    InvalidRequest(String),
    /// 未知子代理类型。
    #[error("未知子代理类型：{0}")]
    UnknownProfile(String),
    /// 父会话不存在。
    #[error("父会话不存在：{0}")]
    ParentSessionNotFound(String),
    /// 嵌套深度达到上限。
    #[error("子代理嵌套深度已达上限（最大 {max} 层，尝试第 {attempted} 层）")]
    DepthExceeded {
        /// 本次尝试的深度。
        attempted: u32,
        /// 允许的最大深度。
        max: u32,
    },
    /// 并发子代理达到上限。
    #[error("并发子代理数量已达上限（{0}）")]
    ConcurrencyLimit(usize),
    /// 后台子代理不存在或不属于当前父会话。
    #[error("后台子代理不存在或不属于当前会话：{0}")]
    UnknownSubagent(String),
    /// 子代理会话不可续聊（缺少类型元数据或状态不允许）。
    #[error("子代理会话不可续聊（session_id={session_id}）：{reason}")]
    NotResumable {
        /// 子会话标识。
        session_id: String,
        /// 不可续聊原因。
        reason: String,
    },
    /// 子代理运行失败（携带子会话 id 与失败原因）。
    #[error("子代理执行失败（session_id={session_id}）：{reason}")]
    Failed {
        /// 子会话标识。
        session_id: String,
        /// 失败原因。
        reason: String,
    },
    /// 子代理被取消。
    #[error("子代理已取消（session_id={session_id}）")]
    Cancelled {
        /// 子会话标识。
        session_id: String,
    },
    /// 子代理模型解析失败（fail closed）。
    #[error("子代理模型解析失败（session_id={session_id}）：{reason}")]
    ModelResolution {
        /// 子会话或父会话标识。
        session_id: String,
        /// 失败原因（不含敏感信息）。
        reason: String,
    },
    /// 请求的隔离模式不可用（worktree 未启用、管理器缺失或创建失败）。
    #[error("子代理隔离不可用：{0}")]
    IsolationUnavailable(String),
    /// 子代理显式模型不可用（鉴权/额度/过载/非法模型等）。
    #[error(
        "子代理模型不可用（session_id={session_id}, model={model}, source={model_source}, code={failure_code}）"
    )]
    ModelUnavailable {
        /// 子会话标识。
        session_id: String,
        /// 生效模型。
        model: String,
        /// 模型来源。
        model_source: String,
        /// 稳定失败码。
        failure_code: String,
    },
    /// 存储错误。
    #[error("存储错误：{0}")]
    Store(String),
}

impl From<StoreError> for SubagentError {
    fn from(error: StoreError) -> Self {
        Self::Store(error.to_string())
    }
}
