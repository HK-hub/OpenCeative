//! TUI 事件与副作用（Effect）定义。

use oc_client::{ClientEvent, ControllerStatus};
use oc_protocol::{
    AgentProfileDescriptor, ApprovalDecision, ApprovalRequest, AskQuestionAnswer,
    ModeCapabilityPack, ModelDescriptorDto, PendingQuestion, Project, RuntimeCostResult, Session,
    SessionController, SkillDescriptor, WorkspaceFileMatch,
};

/// 应用层输入事件。
pub enum AppEvent {
    /// 键盘事件。
    Key(crossterm::event::KeyEvent),
    /// 终端粘贴文本。
    Paste(String),
    /// 终端尺寸变化。
    Resize,
    /// 定时 tick。
    Tick,
    /// Core 连接就绪。
    CoreReady(oc_client::CoreClient),
    /// 连接失败。
    CoreFailed(String),
    /// 项目列表已加载。
    ProjectsLoaded(Vec<Project>),
    /// 会话列表已加载。
    SessionsLoaded(Vec<Session>),
    /// 会话详情与历史快照已加载。
    SessionLoaded {
        /// 会话元数据。
        session: Session,
        /// 活动时间线消息。
        messages: Vec<oc_protocol::MessageNode>,
        /// 待审批列表。
        approvals: Vec<ApprovalRequest>,
        /// 待回答问题列表。
        questions: Vec<PendingQuestion>,
        /// 最后持久事件序号。
        last_seq: u64,
    },
    /// 会话元数据已更新。
    SessionUpdated(Session),
    /// 会话作用域配置已加载（权限模式与默认模型）。
    SessionConfigLoaded {
        /// 权限模式。
        permission_mode: String,
        /// 默认模型标识。
        model: String,
    },
    /// 配置写入成功。
    ConfigApplied {
        /// 配置键。
        key: String,
        /// 生效值。
        value: serde_json::Value,
    },
    /// controller 申请结果。
    ControllerChecked {
        /// 目标会话。
        session_id: String,
        /// 结果。
        result: Result<ControllerStatus, String>,
    },
    /// controller 接管结果。
    ControllerTakenOver {
        /// 目标会话。
        session_id: String,
        /// 接管后的 epoch。
        lease_epoch: u64,
    },
    /// 事件流事件。
    ClientEvent(ClientEvent),
    /// 事件流连接错误。
    EventStreamError(String),
    /// 事件流重连成功。
    EventStreamReconnected,
    /// 审批列表已刷新。
    ApprovalsLoaded(Vec<ApprovalRequest>),
    /// 问题列表已刷新。
    QuestionsLoaded(Vec<PendingQuestion>),
    /// 模型目录已加载。
    ModelsLoaded(Vec<ModelDescriptorDto>),
    /// 模式列表已加载。
    ModesLoaded(Vec<ModeCapabilityPack>),
    /// Agent 列表已加载。
    AgentsLoaded(Vec<AgentProfileDescriptor>),
    /// 技能列表已加载。
    SkillsLoaded(Vec<SkillDescriptor>),
    /// 账单已加载。
    CostLoaded(RuntimeCostResult),
    /// 文件搜索结果。
    FilesSearched(Vec<WorkspaceFileMatch>),
    /// 通用 RPC 失败。
    RpcFailed {
        /// 失败操作上下文文案键。
        context: crate::i18n::Text,
        /// 错误信息。
        message: String,
    },
    /// 轻量提示。
    Notice(crate::i18n::LocalizedText),
}

/// 应用副作用（由运行时异步执行）。
#[derive(Debug)]
pub enum Effect {
    /// 载入项目列表。
    LoadProjects,
    /// 注册项目目录。
    AddProject {
        /// 目录路径。
        path: String,
        /// 展示名称。
        name: String,
    },
    /// 载入会话列表。
    LoadSessions,
    /// 创建新会话。
    CreateSession {
        /// 所属项目。
        project_id: String,
        /// 初始标题。
        title: String,
        /// 初始模式。
        mode: String,
    },
    /// 打开会话（读取详情、消息、审批、问题并订阅事件）。
    OpenSession {
        /// 目标会话。
        session_id: String,
        /// 已有的本地游标（首次为 0）。
        after_seq: u64,
    },
    /// 申请 controller 租约。
    ClaimController(String),
    /// 接管 controller。
    TakeoverController {
        /// 目标会话。
        session_id: String,
        /// 当前持有者。
        controller: SessionController,
    },
    /// 释放 controller。
    ReleaseController {
        /// 目标会话。
        session_id: String,
        /// 当前 epoch。
        lease_epoch: u64,
    },
    /// 提交 turn。
    SubmitTurn {
        /// 目标会话。
        session_id: String,
        /// 当前 epoch。
        lease_epoch: u64,
        /// 提示词。
        prompt: String,
    },
    /// 入队消息。
    EnqueueInbox {
        /// 目标会话。
        session_id: String,
        /// 当前 epoch。
        lease_epoch: u64,
        /// 提示词。
        prompt: String,
    },
    /// 取消当前 turn。
    CancelTurn {
        /// 目标会话。
        session_id: String,
        /// 当前 epoch。
        lease_epoch: u64,
    },
    /// 响应审批。
    RespondApproval {
        /// 目标会话。
        session_id: String,
        /// 审批标识。
        approval_id: String,
        /// 当前 epoch。
        lease_epoch: u64,
        /// 决定。
        decision: ApprovalDecision,
    },
    /// 响应问题组。
    RespondQuestion {
        /// 目标会话。
        session_id: String,
        /// 问题组标识。
        question_id: String,
        /// 当前 epoch。
        lease_epoch: u64,
        /// 逐题回答。
        answers: Vec<AskQuestionAnswer>,
        /// 最终补充。
        supplement: Option<String>,
    },
    /// 更新会话元数据。
    UpdateSession {
        /// 目标会话。
        session_id: String,
        /// 当前 epoch。
        lease_epoch: u64,
        /// 新标题。
        title: Option<String>,
        /// 新模式。
        mode: Option<String>,
        /// 新 Agent Profile。
        agent_profile: Option<String>,
        /// 清空 Agent Profile。
        clear_agent_profile: bool,
    },
    /// 写入会话作用域配置。
    SetSessionConfig {
        /// 目标会话。
        session_id: String,
        /// 配置键。
        key: String,
        /// 新值。
        value: serde_json::Value,
    },
    /// 压缩会话上下文。
    CompactSession {
        /// 目标会话。
        session_id: String,
        /// 当前 epoch。
        lease_epoch: u64,
    },
    /// 刷新待审批列表。
    RefreshApprovals(String),
    /// 刷新待回答问题列表。
    RefreshQuestions(String),
    /// 刷新模型目录。
    LoadModels,
    /// 刷新模式列表。
    LoadModes,
    /// 刷新 Agent 列表。
    LoadAgents,
    /// 刷新技能列表。
    LoadSkills(String),
    /// 刷新账单。
    LoadCost(Option<String>),
    /// 搜索工作区文件。
    SearchFiles {
        /// 目标会话。
        session_id: String,
        /// 查询串。
        query: String,
    },
    /// 重读会话快照（desync 恢复）。
    ResyncSession(String),
    /// 退出前释放资源。
    Shutdown,
}
