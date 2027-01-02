//! 会话、worktree 与 controller 租约协议 DTO。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::agent::MessageNode;

/// 创建会话时可选绑定的 Git worktree 信息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorktreeRef {
    /// worktree 检出的新分支。
    pub branch: String,
    /// 创建新分支所基于的基础分支。
    pub base_branch: String,
    /// 作为会话工作目录的文件系统路径。
    pub path: String,
}

/// 标识会话唯一 active controller 的租约。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionController {
    /// 当前允许修改会话的客户端。
    pub client_id: String,
    /// 单调递增的租约 epoch，过期 epoch 的请求会被拒绝。
    pub lease_epoch: u64,
}

/// 持久化的会话状态。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Session {
    /// 稳定会话标识。
    pub id: String,
    /// 会话所属项目。
    pub project_id: String,
    /// 会话工作模式（`code` / `work` / `design` / `team`）。
    pub mode: String,
    /// 可选的 Agent Profile 标识；`None` 表示使用模式默认画像。
    pub agent_profile: Option<String>,
    /// 会话展示标题。
    pub title: String,
    /// 会话内工具使用的固定工作目录。
    pub cwd: String,
    /// 会话显式授权的附加工作目录（规范化绝对路径，去重且不含主 cwd）。
    pub additional_dirs: Vec<String>,
    /// 创建会话时可选绑定的 worktree 信息。
    pub worktree: Option<WorktreeRef>,
    /// 父会话标识；顶层会话为 `None`，子代理会话指向创建它的父会话。
    pub parent_session_id: Option<String>,
    /// 子代理委派深度：顶层会话为 0，每委派一层加 1。
    pub delegation_depth: u32,
    /// 当前 controller 租约；未认领时为 `None`。
    pub controller: Option<SessionController>,
    /// 直接源会话标识；非分叉会话为 `None`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forked_from_session_id: Option<String>,
    /// 源边界最后包含的消息标识；空前缀为 `None`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forked_from_message_id: Option<String>,
    /// 分叉时间，UTC Unix 毫秒。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forked_at_ms: Option<u64>,
    /// 创建时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
    /// 最近一次状态变更时间，UTC Unix 毫秒。
    pub updated_at_ms: u64,
}

/// 在已注册项目中创建会话的参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CreateSessionParams {
    /// 会话所属项目。
    pub project_id: String,
    /// 会话展示标题。
    pub title: String,
    /// 工作模式；省略时使用 `code`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// 可选 Agent Profile 标识；省略时使用模式默认画像。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_profile: Option<String>,
    /// 未提供 worktree 时可选覆盖的工作目录。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// 附加授权工作目录（会话内工具可访问，规范化后保存；默认空）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_dirs: Vec<String>,
    /// 可选 Git worktree 绑定；存在时优先于 `cwd`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<WorktreeRef>,
}

/// 创建会话的结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionCreateResult {
    /// 新建的会话。
    pub session: Session,
}

/// 更新会话元数据的参数（仅 controller 有效租约可调用）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionUpdateParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// 调用方当前持有的 controller 租约 epoch。
    pub lease_epoch: u64,
    /// 可选的会话展示标题新值。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// 可选的工作模式新值（code/work/design/team/general）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// 可选的 Agent Profile 新值。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_profile: Option<String>,
    /// 为 true 时清空 Agent Profile（与 `agent_profile` 互斥）。
    #[serde(default)]
    pub clear_agent_profile: bool,
    /// 可选的会话工作目录新值（必须是已存在目录，按规范路径保存）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// 可选的附加授权目录新值（替换语义；规范化、去重、去主 cwd）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub additional_dirs: Option<Vec<String>>,
}

/// 更新会话元数据的结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionUpdateResult {
    /// 更新后的会话。
    pub session: Session,
}

/// 列出会话活动时间线消息的结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionMessagesResult {
    /// 按活动时间线从根到头的消息列表。
    pub messages: Vec<MessageNode>,
}

/// 会话分叉边界。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SessionForkBoundary {
    /// 复制完整活动消息链。
    #[default]
    End,
    /// 仅复制指定消息之前的消息。
    BeforeMessage {
        /// 边界消息标识。
        message_id: String,
    },
    /// 复制指定消息及之前的消息。
    ThroughMessage {
        /// 边界消息标识。
        message_id: String,
    },
}

/// 会话分叉工作区策略。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SessionForkWorkspace {
    /// 继承源会话工作目录；同目录时共享 worktree 绑定。
    #[default]
    Inherit,
    /// 创建隔离的 Git worktree。
    NewWorktree {
        /// 可选基础分支；省略时使用源 worktree 分支或仓库默认分支。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base_branch: Option<String>,
    },
}

/// `session.fork` 请求参数：以现有顶层会话为源创建分叉会话，并继承其附加授权目录。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionForkParams {
    /// 源会话标识。
    pub source_session_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// 调用方当前持有的 controller 租约 epoch。
    pub lease_epoch: u64,
    /// 可选新会话标题；省略时使用「源标题 (fork)」。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// 分叉边界；省略时复制完整活动消息链。
    #[serde(default)]
    pub boundary: SessionForkBoundary,
    /// 可选覆盖工作模式。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// 可选覆盖 Agent Profile。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_profile: Option<String>,
    /// 可选覆盖工作目录。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// 可选会话作用域模型覆盖。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// 可选会话作用域权限模式覆盖。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<String>,
    /// 工作区策略。
    #[serde(default)]
    pub workspace: SessionForkWorkspace,
}

/// 只包含会话标识的参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionIdParams {
    /// 目标会话标识。
    pub session_id: String,
}

/// 列出会话的结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionListResult {
    /// 按创建顺序排列的未删除会话列表（包含已归档会话）。
    pub sessions: Vec<Session>,
    /// 处于归档状态的会话标识，客户端据此在列表/选择器中标记。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub archived_session_ids: Vec<String>,
}

/// `session.archive` 请求参数（仅 controller 有效租约可调用）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionArchiveParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// 调用方当前持有的 controller 租约 epoch。
    pub lease_epoch: u64,
    /// `true` 归档；`false` 取消归档。
    pub archived: bool,
}

/// `session.archive` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionArchiveResult {
    /// 更新后的会话。
    pub session: Session,
    /// 会话当前是否处于归档状态。
    pub archived: bool,
}

/// `session.delete` 请求参数（仅 controller 有效租约可调用）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionDeleteParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// 调用方当前持有的 controller 租约 epoch。
    pub lease_epoch: u64,
}

/// `session.delete` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionDeleteResult {
    /// 被标记删除的会话标识。
    pub session_id: String,
    /// 固定为 `true`：会话已从列表与读取视图隐藏（审计事件保留）。
    pub deleted: bool,
}

/// 申请 active controller 租约的参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ControllerClaimParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 申请控制权的客户端。
    pub client_id: String,
}

/// 申请 controller 租约的结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ControllerClaimResult {
    /// 请求方当前是否持有有效租约。
    pub leased: bool,
    /// 申请结束后的当前持有者；幂等重入或冲突时返回。
    pub controller: Option<SessionController>,
}

/// 释放 controller 租约的参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ControllerReleaseParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 当前持有租约的客户端。
    pub client_id: String,
    /// 客户端观察到的租约 epoch。
    pub lease_epoch: u64,
}

/// 移交 controller 租约的参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ControllerTransferParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 当前持有 controller 的客户端。
    pub from_client_id: String,
    /// 应获得下一 epoch 的客户端。
    pub to_client_id: String,
    /// 当前 controller 观察到的租约 epoch。
    pub lease_epoch: u64,
}

/// 释放或移交 controller 租约的结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ControllerMutationResult {
    /// 请求是否与当前租约匹配并生效。
    pub applied: bool,
    /// 变更后的 controller；成功释放后为 `None`。
    pub controller: Option<SessionController>,
}
