//! 应用副作用（Effect）：由 reducer 产生、运行时异步执行。

use oc_protocol::{ApprovalDecision, AskQuestionAnswer, MessageAttachment, SessionController};

/// 应用副作用（由运行时异步执行；部分终端输出类副作用由主循环直接执行）。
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
        /// 附加授权工作目录。
        additional_dirs: Vec<String>,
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
        /// 多模态附件。
        attachments: Vec<MessageAttachment>,
    },
    /// 入队消息。
    EnqueueInbox {
        /// 目标会话。
        session_id: String,
        /// 当前 epoch。
        lease_epoch: u64,
        /// 提示词。
        prompt: String,
        /// 多模态附件。
        attachments: Vec<MessageAttachment>,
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
        /// 新工作目录。
        cwd: Option<String>,
        /// 附加授权目录（替换语义）。
        additional_dirs: Option<Vec<String>>,
    },
    /// 归档或取消归档会话。
    ArchiveSession {
        /// 目标会话。
        session_id: String,
        /// 当前 epoch。
        lease_epoch: u64,
        /// 是否归档。
        archived: bool,
    },
    /// 软删除会话。
    DeleteSession {
        /// 目标会话。
        session_id: String,
        /// 当前 epoch。
        lease_epoch: u64,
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
    /// 删除会话作用域配置覆盖。
    UnsetSessionConfig {
        /// 目标会话。
        session_id: String,
        /// 配置键。
        key: String,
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
    /// 查询并准备确认本会话可终止的后台任务与终端。
    PrepareStopSessionTasks {
        /// 目标会话。
        session_id: String,
    },
    /// 重读会话快照（desync 恢复）。
    ResyncSession(String),
    /// 退出前释放资源。
    Shutdown,
    /// 扩展副作用（Inbox/检查点/面板/终端/设置等，见 `effect_extra`）。
    Extra(super::effect_extra::EffectExt),
}
