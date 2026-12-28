//! Agent Teams 结构化协议请求、状态机与握手 DTO。

const KIND_SHUTDOWN: &str = "shutdown";
const KIND_PLAN_APPROVAL: &str = "plan_approval";
const STATUS_PENDING: &str = "pending";
const STATUS_APPROVED: &str = "approved";
const STATUS_REJECTED: &str = "rejected";
const STATUS_EXPIRED: &str = "expired";
const STATUS_CANCELLED: &str = "cancelled";

/// 团队协议请求类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TeamRequestKind {
    /// lead 请求 teammate 协作式关闭。
    Shutdown,
    /// teammate 请求 lead 审批计划。
    PlanApproval,
}

impl TeamRequestKind {
    /// 转换为数据库稳定字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Shutdown => KIND_SHUTDOWN,
            Self::PlanApproval => KIND_PLAN_APPROVAL,
        }
    }

    /// 从数据库字符串解析。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            KIND_SHUTDOWN => Some(Self::Shutdown),
            KIND_PLAN_APPROVAL => Some(Self::PlanApproval),
            _ => None,
        }
    }
}

/// 协议请求生命周期状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TeamRequestStatus {
    /// 等待响应。
    Pending,
    /// 已批准。
    Approved,
    /// 已拒绝。
    Rejected,
    /// 已超过有效期。
    Expired,
    /// 被取消（关闭团队、调用方取消或进程退出补偿）。
    Cancelled,
}

impl TeamRequestStatus {
    /// 转换为数据库稳定字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => STATUS_PENDING,
            Self::Approved => STATUS_APPROVED,
            Self::Rejected => STATUS_REJECTED,
            Self::Expired => STATUS_EXPIRED,
            Self::Cancelled => STATUS_CANCELLED,
        }
    }

    /// 从数据库字符串解析。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            STATUS_PENDING => Some(Self::Pending),
            STATUS_APPROVED => Some(Self::Approved),
            STATUS_REJECTED => Some(Self::Rejected),
            STATUS_EXPIRED => Some(Self::Expired),
            STATUS_CANCELLED => Some(Self::Cancelled),
            _ => None,
        }
    }

    /// 是否仍可被解析。
    pub fn is_pending(self) -> bool {
        matches!(self, Self::Pending)
    }
}

/// 持久化团队协议请求；`id` 同时作为请求关联标识。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamRequest {
    /// 请求标识。
    pub id: String,
    /// 所属团队（lead 会话标识）。
    pub team_id: String,
    /// 请求类别。
    pub kind: TeamRequestKind,
    /// 发起方会话。
    pub requester_session_id: String,
    /// 发起方名称（成员名或 `lead`）。
    pub requester_name: String,
    /// 目标会话。
    pub target_session_id: String,
    /// 目标名称（成员名或 `lead`）。
    pub target_name: String,
    /// 当前状态。
    pub status: TeamRequestStatus,
    /// 请求载荷：shutdown 为可选原因，plan approval 为计划正文。
    pub payload: String,
    /// 解析说明：shutdown 拒绝原因或 plan 审批反馈。
    pub resolution: Option<String>,
    /// 创建时间。
    pub created_at_ms: u64,
    /// 过期时间；`None` 表示不过期（当前调用方始终设置显式超时）。
    pub expires_at_ms: Option<u64>,
    /// 解析时间；未解析时为 `None`。
    pub resolved_at_ms: Option<u64>,
}

/// 创建团队协议请求的草稿；`id` 与状态由仓储生成。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamRequestDraft {
    /// 所属团队。
    pub team_id: String,
    /// 请求类别。
    pub kind: TeamRequestKind,
    /// 发起方会话。
    pub requester_session_id: String,
    /// 发起方名称。
    pub requester_name: String,
    /// 目标会话。
    pub target_session_id: String,
    /// 目标名称。
    pub target_name: String,
    /// 请求载荷。
    pub payload: String,
    /// 创建时间。
    pub created_at_ms: u64,
    /// 过期时间。
    pub expires_at_ms: Option<u64>,
}

/// 创建请求的原子结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TeamRequestInsert {
    /// 成功创建请求。
    Created(Box<TeamRequest>),
    /// 同团队同类别同目标已存在待处理请求。
    DuplicatePending,
}

/// 解析请求的原子结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TeamRequestResolution {
    /// 本次调用完成状态迁移。
    Resolved(TeamRequest),
    /// 请求不存在。
    NotFound,
    /// 请求已是终态，保留首次决定。
    AlreadyResolved(TeamRequest),
    /// 请求已过期；仓储已将其置为 `expired`。
    Expired(TeamRequest),
}

/// lead 发起协作式关闭的应用层请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamShutdownRequest {
    /// 发起关闭请求的 lead 会话。
    pub lead_session_id: String,
    /// 目标 teammate 名称。
    pub target_name: String,
    /// 可选关闭原因。
    pub reason: Option<String>,
}

/// teammate 响应关闭请求的应用层请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamShutdownResponseRequest {
    /// 响应方 teammate 会话。
    pub session_id: String,
    /// 对应的关闭请求标识。
    pub request_id: String,
    /// `true` 批准关闭，`false` 拒绝并继续工作。
    pub approve: bool,
    /// 拒绝时必须提供的原因。
    pub reason: Option<String>,
}

/// 协作式关闭的最终结果（返回给 lead 工具与 teammate 工具）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TeamShutdownOutcome {
    /// teammate 已批准关闭并优雅停止。
    Approved,
    /// teammate 拒绝关闭并继续工作。
    Rejected {
        /// 拒绝原因。
        reason: String,
    },
    /// 超过宽限期未响应，已强制停止。
    Expired,
    /// 请求被发起方取消。
    Cancelled,
}

/// teammate 提交计划的应用层请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamPlanSubmitRequest {
    /// 提交计划的 teammate 会话。
    pub session_id: String,
    /// 可选计划摘要。
    pub summary: Option<String>,
    /// 计划正文。
    pub plan: String,
}

/// lead 解析计划审批的应用层请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamPlanResolveRequest {
    /// 审批方 lead 会话。
    pub lead_session_id: String,
    /// 计划请求标识。
    pub request_id: String,
    /// 是否批准。
    pub approve: bool,
    /// 可选反馈（拒绝时建议提供）。
    pub feedback: Option<String>,
}

/// 计划审批结果（返回给阻塞等待的 teammate）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamPlanDecision {
    /// 计划请求标识。
    pub request_id: String,
    /// 是否批准。
    pub approved: bool,
    /// 审批反馈。
    pub feedback: Option<String>,
}
