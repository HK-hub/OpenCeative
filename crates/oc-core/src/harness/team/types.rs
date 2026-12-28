//! Agent Teams 领域类型：团队、成员、邮箱消息、请求/回执与状态枚举。

/// lead 的规范名称。
pub const TEAM_LEAD_NAME: &str = "lead";
/// Claude Code 团队习惯使用的 lead 寻址别名。
pub const TEAM_LEAD_ALIAS: &str = "team-lead";
/// 广播收件人目标。
pub const TEAM_BROADCAST_TARGET: &str = "*";
/// 成员名称最大字符数。
pub const MAX_TEAM_MEMBER_NAME_CHARS: usize = 64;
/// 成员角色描述最大字符数。
pub const MAX_TEAM_ROLE_CHARS: usize = 200;
/// teammate 初始任务提示词最大字符数。
pub const MAX_TEAM_PROMPT_CHARS: usize = 32_768;
/// 单次从邮箱领取消息的最大条数。
pub const MAX_TEAM_INBOX_BATCH: u32 = 32;

const STATUS_RUNNING: &str = "running";
const STATUS_IDLE: &str = "idle";
const STATUS_FAILED: &str = "failed";
const STATUS_CANCELLED: &str = "cancelled";
const KIND_MESSAGE: &str = "message";
const KIND_RESULT: &str = "result";

/// 团队成员生命周期状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TeamMemberStatus {
    /// 正在执行一轮 turn 或启动。
    Running,
    /// 已完成当前工作，等待新消息。
    Idle,
    /// 执行失败并退出。
    Failed,
    /// 被关闭/取消并退出。
    Cancelled,
}

impl TeamMemberStatus {
    /// 转换为数据库稳定字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => STATUS_RUNNING,
            Self::Idle => STATUS_IDLE,
            Self::Failed => STATUS_FAILED,
            Self::Cancelled => STATUS_CANCELLED,
        }
    }

    /// 从数据库字符串解析。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            STATUS_RUNNING => Some(Self::Running),
            STATUS_IDLE => Some(Self::Idle),
            STATUS_FAILED => Some(Self::Failed),
            STATUS_CANCELLED => Some(Self::Cancelled),
            _ => None,
        }
    }

    /// 成员是否可接收并处理新消息（运行中或空闲）。
    pub fn is_active(self) -> bool {
        matches!(self, Self::Running | Self::Idle)
    }
}

/// 团队邮箱消息类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TeamMessageKind {
    /// 成员/lead 之间的普通消息。
    Message,
    /// teammate 一轮结束时自动回传的最终结果。
    Result,
}

impl TeamMessageKind {
    /// 转换为数据库稳定字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Message => KIND_MESSAGE,
            Self::Result => KIND_RESULT,
        }
    }

    /// 从数据库字符串解析。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            KIND_MESSAGE => Some(Self::Message),
            KIND_RESULT => Some(Self::Result),
            _ => None,
        }
    }
}

/// 持久化团队定义；`lead_session_id` 同时作为团队标识。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Team {
    /// lead 会话标识（团队主键）。
    pub lead_session_id: String,
    /// 团队名称（默认取 lead 会话标题）。
    pub name: String,
    /// 创建时间。
    pub created_at_ms: u64,
    /// 最近更新时间。
    pub updated_at_ms: u64,
}

/// 已注册的团队成员（teammate）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamMember {
    /// 成员会话标识。
    pub session_id: String,
    /// 所属团队（lead 会话标识）。
    pub team_id: String,
    /// 团队内唯一名称。
    pub name: String,
    /// 角色描述。
    pub role: String,
    /// 当前生命周期状态。
    pub status: TeamMemberStatus,
    /// 加入时间。
    pub created_at_ms: u64,
    /// 最近状态更新时间。
    pub updated_at_ms: u64,
}

/// 团队邮箱中的一条持久消息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamMessage {
    /// 消息标识。
    pub id: String,
    /// 所属团队（lead 会话标识）。
    pub team_id: String,
    /// 发送方会话标识。
    pub sender_session_id: String,
    /// 发送方名称（成员名或 `lead`）。
    pub sender_name: String,
    /// 收件方会话标识。
    pub recipient_session_id: String,
    /// 收件方名称（成员名或 `lead`）。
    pub recipient_name: String,
    /// 消息类别。
    pub kind: TeamMessageKind,
    /// 消息正文。
    pub content: String,
    /// 入队时间。
    pub created_at_ms: u64,
    /// 被收件方领取/投递的时间；`None` 表示仍在邮箱中等待。
    pub delivered_at_ms: Option<u64>,
}

/// 创建/确保团队存在的持久化草稿。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamDraft {
    /// lead 会话标识。
    pub lead_session_id: String,
    /// lead 会话所属项目。
    pub project_id: String,
    /// 团队名称。
    pub name: String,
    /// 创建时间。
    pub created_at_ms: u64,
}

/// 注册成员的持久化草稿。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamMemberDraft {
    /// 成员会话标识。
    pub session_id: String,
    /// 所属团队。
    pub team_id: String,
    /// 团队内唯一名称。
    pub name: String,
    /// 角色描述。
    pub role: String,
    /// 初始状态。
    pub status: TeamMemberStatus,
    /// 加入时间。
    pub created_at_ms: u64,
}

/// 成员注册的原子结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TeamMemberInsert {
    /// 成功创建成员。
    Created(TeamMember),
    /// 已达到团队人数上限。
    LimitReached(usize),
    /// 名称已被同团队其他成员占用。
    NameTaken(String),
}

/// 入队一条邮箱消息的草稿；ID 与投递状态由仓储生成。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamMessageDraft {
    /// 所属团队。
    pub team_id: String,
    /// 发送方会话标识。
    pub sender_session_id: String,
    /// 发送方名称。
    pub sender_name: String,
    /// 收件方会话标识。
    pub recipient_session_id: String,
    /// 收件方名称。
    pub recipient_name: String,
    /// 消息类别。
    pub kind: TeamMessageKind,
    /// 消息正文。
    pub content: String,
    /// 入队时间。
    pub created_at_ms: u64,
}

/// 会话的团队归属：lead 自身 `member=None`，teammate 为 `Some`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamMembership {
    /// 所属团队。
    pub team: Team,
    /// 成员记录（lead 为 `None`）。
    pub member: Option<TeamMember>,
}

/// 创建 teammate 的应用层请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamSpawnRequest {
    /// 创建团队/队友的顶层 lead 会话。
    pub lead_session_id: String,
    /// 团队内唯一成员名称。
    pub name: String,
    /// 角色描述。
    pub role: String,
    /// 初始自包含任务提示词。
    pub prompt: String,
}

/// 发送团队消息的应用层请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamSendRequest {
    /// 发送方会话（lead 或 teammate）。
    pub sender_session_id: String,
    /// 收件人：成员名、`lead`/`team-lead` 或 `*`。
    pub to: String,
    /// 消息正文。
    pub content: String,
}

/// 发送团队消息的回执。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamSendReceipt {
    /// 已入队的收件人名称列表（广播时多个）。
    pub recipients: Vec<String>,
}

/// 团队 roster 快照。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamRoster {
    /// 团队定义。
    pub team: Team,
    /// 全部 teammate（不含 lead）。
    pub members: Vec<TeamMember>,
}

/// 判断目标名是否指向 lead（`lead` 或 `team-lead`，大小写不敏感）。
pub fn is_lead_target(target: &str) -> bool {
    let trimmed = target.trim();
    trimmed.eq_ignore_ascii_case(TEAM_LEAD_NAME) || trimmed.eq_ignore_ascii_case(TEAM_LEAD_ALIAS)
}
