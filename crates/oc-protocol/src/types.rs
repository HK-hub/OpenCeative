//! 会话、控制器、事件、工具与 Agent 步骤的协议 DTO。
//!
//! 这些类型不包含运行时行为。除非字段名另有说明，
//! 时间戳统一表示 UTC Unix 毫秒。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 附着到 Core 的客户端身份与版本信息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ClientInfo {
    /// 稳定客户端标识，例如 `opencreative-desktop`。
    pub name: String,
    /// 客户端发布版本。
    pub version: String,
}

/// `initialize` 握手请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InitializeParams {
    /// 客户端期望使用的协议版本。
    pub protocol_version: String,
    /// 客户端名称与版本。
    pub client: ClientInfo,
    /// 客户端声明或请求的能力列表。
    #[serde(default)]
    pub capabilities: Vec<String>,
    /// 每次启动生成的本地 IPC Token，不得写入日志或事件。
    pub auth_token: String,
}

/// `initialize` 成功后的结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InitializeResult {
    /// Core 接受的协议版本。
    pub protocol_version: String,
    /// 本地 Core 二进制版本。
    pub server_version: String,
    /// Core 支持的能力名称列表。
    pub capabilities: Vec<String>,
    /// Core 当前 UTC Unix 毫秒时间。
    pub server_time_ms: u64,
}

/// `runtime.health` 暴露的粗粒度运行状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeStatus {
    /// Core 已完成启动，可以处理请求。
    Ready,
}

/// `runtime.health` 返回的健康快照。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HealthResult {
    /// 当前运行状态。
    pub status: RuntimeStatus,
    /// SQLite 存储是否完成初始化并可查询。
    pub database_ready: bool,
    /// 已持久化的会话数量。
    pub session_count: u64,
    /// 当前是否实际运行在可用的 OS 沙箱中。
    pub sandboxed: bool,
    /// 数据库配置解析出的执行环境：`native` 或 `sandboxed`。
    pub execution_environment: String,
}

/// 注册已存在本地项目目录的参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectAddParams {
    /// 指向项目目录的绝对或相对文件系统路径。
    pub path: String,
    /// 在客户端展示的项目名称。
    pub name: String,
}

/// 已注册的本地项目。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Project {
    /// 稳定项目标识。
    pub id: String,
    /// 规范化后的项目绝对目录路径。
    pub path: String,
    /// 在客户端展示的项目名称。
    pub name: String,
    /// 创建时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
}

/// 列出项目的结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectListResult {
    /// 按创建顺序排列的项目列表。
    pub projects: Vec<Project>,
}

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
    /// 会话展示标题。
    pub title: String,
    /// 会话内工具使用的固定工作目录。
    pub cwd: String,
    /// 创建会话时可选绑定的 worktree 信息。
    pub worktree: Option<WorktreeRef>,
    /// 当前 controller 租约；未认领时为 `None`。
    pub controller: Option<SessionController>,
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
    /// 未提供 worktree 时可选覆盖的工作目录。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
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

/// 只包含会话标识的参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionIdParams {
    /// 目标会话标识。
    pub session_id: String,
}

/// 列出会话的结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionListResult {
    /// 按创建顺序排列的会话列表。
    pub sessions: Vec<Session>,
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

/// Core 发出的只追加会话事件类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    /// 会话元数据与工作目录已创建。
    SessionCreated,
    /// 客户端已取得 active controller 租约。
    ControllerClaimed,
    /// Active controller 已释放租约。
    ControllerReleased,
    /// Active controller 已将租约移交给另一客户端。
    ControllerTransferred,
    /// 已启动一轮 Agent turn。
    TurnStarted,
    /// 模型返回了助手消息。
    AssistantMessage,
    /// 工具开始执行。
    ToolCallStarted,
    /// 工具执行完成或失败。
    ToolCallCompleted,
    /// 需要人审批高风险工具调用。
    ApprovalRequested,
    /// 人已对审批请求作出决定。
    ApprovalResolved,
    /// Turn 已正常完成。
    TurnCompleted,
    /// Turn 因错误失败。
    TurnFailed,
    /// Turn 被用户或调度器取消。
    TurnCancelled,
    /// 会话上下文被压缩为新的追加式摘要。
    ContextCompacted,
}

/// 会话事件流中的只追加事件。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Event {
    /// 会话内从 1 开始严格递增的序号。
    pub seq: u64,
    /// 事件所属会话。
    pub session_id: String,
    /// 客户端用于类型化投影的事件类型。
    pub kind: EventKind,
    /// 事件类型相关的 JSON 载荷。
    pub payload: Value,
    /// 创建时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
}

/// 读取游标后会话事件的参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ListEventsParams {
    /// 请求的事件流所属会话。
    pub session_id: String,
    /// 只返回 `seq` 严格大于该值的事件。
    #[serde(default)]
    pub after_seq: u64,
    /// 可选分页大小，Core 会应用自身上限。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// 一页会话事件及下次读取游标。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ListEventsResult {
    /// 按序号升序排列的事件。
    pub events: Vec<Event>,
    /// 下次请求应传入的 `after_seq`。
    pub next_after_seq: u64,
    /// 为 true 时客户端必须重新拉取完整快照，而非继续增量回放。
    pub requires_snapshot: bool,
}

/// 已记录工具调用的生命周期状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ToolStatus {
    /// 模型已提出该工具调用。
    Pending,
    /// 已批准的调用正在执行。
    Running,
    /// 工具执行完成且没有工具级错误。
    Succeeded,
    /// 工具失败或返回执行错误。
    Failed,
    /// 人工或策略拒绝了该调用。
    Rejected,
}

/// 已记录的模型工具调用请求。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ToolCall {
    /// 稳定工具调用标识。
    pub id: String,
    /// 提出该调用的 Agent run。
    pub run_id: String,
    /// 已注册的工具名称。
    pub name: String,
    /// 传给工具、已通过校验的 JSON 参数。
    pub arguments: Value,
    /// 当前执行状态。
    pub status: ToolStatus,
    /// 已签发的单次执行 ticket 标识。
    pub ticket_id: Option<String>,
}

/// 人工审批工具调用时展示的风险级别。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalRisk {
    /// 只读或非破坏性操作。
    Low,
    /// 可能修改文件或访问外部服务的操作。
    Medium,
    /// 破坏性操作或任意命令执行。
    High,
}

/// Active controller 对审批请求给出的决定。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalDecision {
    /// 允许这一精确调用继续执行。
    Allow,
    /// 拒绝调用，模型将收到拒绝结果。
    Deny,
}

/// 执行高风险工具前向人发起的审批请求。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ApprovalRequest {
    /// 稳定审批请求标识。
    pub id: String,
    /// 本审批覆盖的工具调用。
    pub tool_call_id: String,
    /// 用于展示与策略判断的风险分类。
    pub risk: ApprovalRisk,
    /// 对即将审批动作的简明中文摘要。
    pub summary: String,
    /// 可选过期时间，UTC Unix 毫秒。
    pub expires_at_ms: Option<u64>,
    /// 已处理时的决定；待处理时为 `None`。
    pub decision: Option<ApprovalDecision>,
}

/// 只追加的上下文压缩记录。
///
/// 原始历史不会被删除。重建上下文时使用 `summary` 替换被压缩片段，
/// 并从保留边界开始保留后续消息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Compaction {
    /// 对被压缩历史片段的模型摘要。
    pub summary: String,
    /// 第一条保留的消息标识；不保留旧消息时为 `None`。
    pub first_kept_message_id: Option<String>,
    /// 压缩前估算的 token 数。
    pub tokens_before: u64,
    /// 压缩边界处冻结的 system prompt 与工具声明快照。
    pub system_snapshot: Option<Value>,
}

/// 将工具调用绑定到所属 run 与参数摘要的单次授权。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ToolTicket {
    /// 只能消费一次的唯一 ticket 标识。
    pub id: String,
    /// 拥有该调用的 Agent run。
    pub run_id: String,
    /// 该调用在本轮中的零基提案序号。
    pub call_index: u32,
    /// 本 ticket 授权的工具名。
    pub tool_name: String,
    /// 规范化参数的摘要，用于防止审批后被替换参数。
    pub arguments_digest: String,
    /// 签发时间，UTC Unix 毫秒。
    pub issued_at_ms: u64,
}

/// 纯 `AgentRun` 状态机输出的决策步骤。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentRunStep {
    /// Driver 应执行指定序号的模型调用。
    CallModel {
        /// 本次 run 内从 1 开始的模型调用序号。
        step: u32,
    },
    /// Driver 应执行这一批精确授权的工具调用。
    CallTools {
        /// 本批工具调用对应的 ticket。
        tickets: Vec<ToolTicket>,
    },
    /// 运行完成，不再允许新的模型或工具调用。
    Done {
        /// 返回给用户的最终助手回复。
        final_response: String,
    },
}

/// 编译期插件提供的声明式能力包。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ModeCapabilityPack {
    /// 稳定能力包标识，例如 `code`。
    pub id: String,
    /// 能力包版本。
    pub version: String,
    /// 支持工作流的可读说明。
    pub description: String,
    /// 该能力包暴露的内置或插件工具名称。
    pub tool_names: Vec<String>,
    /// 客户端可选的 UI surface 标识。
    pub ui_surface: Option<String>,
}

/// 编译期插件的身份与版本元数据。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PluginDescriptor {
    /// 唯一插件标识。
    pub id: String,
    /// 插件版本。
    pub version: String,
    /// 插件用途说明。
    pub description: String,
}

/// 会话消息角色。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MessageRole {
    /// 系统提示消息。
    System,
    /// 用户输入消息。
    User,
    /// 助手回复消息。
    Assistant,
    /// 工具执行结果消息。
    Tool,
}

/// Provider 协议无关的工具调用声明。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ToolCallSpec {
    /// Provider 返回的调用标识，用于关联工具结果消息。
    pub id: String,
    /// 工具名称。
    pub name: String,
    /// 原始 JSON 参数字符串，执行前必须校验。
    pub arguments: String,
}

/// 持久化的会话消息节点。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MessageNode {
    /// 稳定消息标识。
    pub id: String,
    /// 消息所属会话。
    pub session_id: String,
    /// 父消息标识；线性会话时为上一条消息。
    pub parent_id: Option<String>,
    /// 消息角色。
    pub role: MessageRole,
    /// 文本内容。
    pub content: String,
    /// 助手消息中的工具调用声明。
    pub tool_calls: Vec<ToolCallSpec>,
    /// 工具结果消息关联的工具调用标识。
    pub tool_call_id: Option<String>,
    /// 创建时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
}

/// `turn.start` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TurnStartParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// 调用方当前持有的 controller 租约 epoch。
    pub lease_epoch: u64,
    /// 用户输入提示词。
    pub prompt: String,
}

/// Turn 的最终状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TurnResultStatus {
    /// 正常完成。
    Completed,
    /// 被取消。
    Cancelled,
}

/// `turn.start` 成功返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TurnStartResult {
    /// 本次 Agent run 标识。
    pub run_id: String,
    /// 所属 turn 标识。
    pub turn_id: String,
    /// Turn 最终状态。
    pub status: TurnResultStatus,
    /// 助手最终回复；取消时为空字符串。
    pub final_response: String,
    /// 本次 run 消耗的模型调用次数。
    pub model_calls: u32,
}

/// `turn.cancel` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TurnCancelParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// 调用方当前持有的 controller 租约 epoch。
    pub lease_epoch: u64,
}

/// `turn.cancel` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TurnCancelResult {
    /// 是否存在运行中的 turn 并已发送取消信号。
    pub cancel_requested: bool,
}

/// `approval.respond` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ApprovalRespondParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 审批请求标识。
    pub approval_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// 调用方当前持有的 controller 租约 epoch。
    pub lease_epoch: u64,
    /// 审批决定。
    pub decision: ApprovalDecision,
}

/// `approval.respond` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ApprovalRespondResult {
    /// 是否成功找到并解决待审批请求。
    pub resolved: bool,
}

/// `session.compact` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionCompactParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// 调用方当前持有的 controller 租约 epoch。
    pub lease_epoch: u64,
    /// 可选压缩指引，例如重点关注的文件或任务。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
}

/// `session.compact` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionCompactResult {
    /// 是否实际生成了压缩摘要。
    pub compacted: bool,
    /// 新摘要文本；未压缩时为空字符串。
    pub summary: String,
    /// 压缩前估算的上下文 token 数。
    pub tokens_before: u64,
    /// 保留消息段的起始消息标识。
    pub first_kept_message_id: Option<String>,
}

/// 配置中心 RPC 未显式传入操作者时使用的默认标识。
pub const DEFAULT_CONFIG_ACTOR: &str = "rpc";

fn default_config_actor() -> String {
    DEFAULT_CONFIG_ACTOR.to_owned()
}

/// `config.list` 请求参数。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConfigListParams {
    /// 按分类过滤。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// 按标签过滤。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
}

/// 协议暴露的配置定义 DTO。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConfigDefinitionDto {
    /// 配置键。
    pub config_key: String,
    /// 分类。
    pub category: String,
    /// 标签列表。
    pub tags: Vec<String>,
    /// 值类型字符串。
    pub value_type: String,
    /// 默认值。
    pub default_value: Value,
    /// 中文说明。
    pub description: String,
    /// 约束条件。
    pub constraints: Value,
    /// 是否为凭据引用。
    pub is_secret_ref: bool,
    /// 是否允许用户修改。
    pub is_editable: bool,
    /// 创建时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
    /// 更新时间，UTC Unix 毫秒。
    pub updated_at_ms: u64,
}

/// `config.list` 返回结果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConfigListResult {
    /// 配置定义列表。
    pub definitions: Vec<ConfigDefinitionDto>,
}

/// `config.get` 请求参数；上下文参数用于计算作用域优先级。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConfigGetParams {
    /// 配置键。
    pub config_key: String,
    /// 当前项目 ID。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// 当前模式 ID。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// 当前 Agent Profile ID。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_profile: Option<String>,
    /// 当前会话 ID。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

/// 解析后的有效配置 DTO。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConfigResolvedDto {
    /// 配置定义。
    pub definition: ConfigDefinitionDto,
    /// 最终生效值。
    pub value: Value,
    /// 覆盖来源作用域类型。
    pub source_scope_type: Option<String>,
    /// 覆盖来源作用域 ID。
    pub source_scope_id: Option<String>,
    /// 覆盖记录版本。
    pub source_version: Option<u64>,
}

/// `config.set` 请求参数。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConfigSetParams {
    /// 配置键。
    pub config_key: String,
    /// 作用域类型：user/project/mode/agent_profile/session。
    pub scope_type: String,
    /// 作用域 ID；user 为空字符串。
    #[serde(default)]
    pub scope_id: String,
    /// 新值。
    pub value: Value,
    /// 乐观并发期望版本。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_version: Option<u64>,
    /// 操作者标识。
    #[serde(default = "default_config_actor")]
    pub actor: String,
    /// 变更说明。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// 配置覆盖值 DTO。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConfigValueDto {
    /// 配置键。
    pub config_key: String,
    /// 作用域类型。
    pub scope_type: String,
    /// 作用域 ID。
    pub scope_id: String,
    /// JSON 值。
    pub value: Value,
    /// 乐观并发版本。
    pub version: u64,
    /// 创建时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
    /// 更新时间，UTC Unix 毫秒。
    pub updated_at_ms: u64,
}

/// `config.unset` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConfigUnsetParams {
    /// 配置键。
    pub config_key: String,
    /// 作用域类型。
    pub scope_type: String,
    /// 作用域 ID。
    #[serde(default)]
    pub scope_id: String,
}

/// `config.unset` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConfigUnsetResult {
    /// 是否删除了已有覆盖值。
    pub removed: bool,
}

/// `config.history` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConfigHistoryParams {
    /// 配置键。
    pub config_key: String,
    /// 最多返回条数；`None` 使用默认上限。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// 配置历史记录 DTO。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConfigHistoryEntryDto {
    /// 历史记录 ID。
    pub id: String,
    /// 配置键。
    pub config_key: String,
    /// 作用域类型。
    pub scope_type: String,
    /// 作用域 ID。
    pub scope_id: String,
    /// 变更前值。
    pub old_value: Option<Value>,
    /// 变更后值。
    pub new_value: Option<Value>,
    /// 操作者。
    pub actor: String,
    /// 变更说明。
    pub reason: Option<String>,
    /// 变更时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
}

/// `config.history` 返回结果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConfigHistoryResult {
    /// 历史记录列表（最新在前）。
    pub entries: Vec<ConfigHistoryEntryDto>,
}
