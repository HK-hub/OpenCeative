//! 用户提问请求值对象。

use oc_protocol::AskQuestionItem;

/// 工具发起一次用户提问所需的完整上下文。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestionRequest {
    /// 所属会话。
    pub session_id: String,
    /// 所属 run。
    pub run_id: String,
    /// 所属 turn。
    pub turn_id: String,
    /// 发起提问的模型工具调用标识；跨重启恢复时用于补齐 tool result。
    pub tool_call_id: String,
    /// 发起提问时的 controller 租约 epoch。
    pub controller_epoch: Option<u64>,
    /// 等待超时毫秒数；`None` 表示一直等待。
    pub timeout_ms: Option<u64>,
    /// 问题列表。
    pub questions: Vec<AskQuestionItem>,
}

/// 已持久化问题组的生命周期状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestionStatus {
    /// 等待用户回答。
    Pending,
    /// 用户已提交答案。
    Resolved,
    /// 等待被取消。
    Cancelled,
    /// 等待超时。
    Expired,
}

impl QuestionStatus {
    /// 转换为数据库与事件使用的稳定字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => super::constants::QUESTION_STATUS_PENDING,
            Self::Resolved => super::constants::QUESTION_STATUS_RESOLVED,
            Self::Cancelled => super::constants::QUESTION_STATUS_CANCELLED,
            Self::Expired => super::constants::QUESTION_STATUS_EXPIRED,
        }
    }

    /// 从数据库字符串解析状态。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            super::constants::QUESTION_STATUS_PENDING => Some(Self::Pending),
            super::constants::QUESTION_STATUS_RESOLVED => Some(Self::Resolved),
            super::constants::QUESTION_STATUS_CANCELLED => Some(Self::Cancelled),
            super::constants::QUESTION_STATUS_EXPIRED => Some(Self::Expired),
            _ => None,
        }
    }
}

/// 问题组持久化记录（领域值对象）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestionRecord {
    /// 问题组标识。
    pub id: String,
    /// 所属会话。
    pub session_id: String,
    /// 所属 run。
    pub run_id: String,
    /// 所属 turn。
    pub turn_id: String,
    /// 发起提问的模型工具调用标识。
    pub tool_call_id: String,
    /// 发起提问时的 controller 租约 epoch。
    pub controller_epoch: Option<u64>,
    /// 问题列表。
    pub questions: Vec<AskQuestionItem>,
    /// 当前状态。
    pub status: QuestionStatus,
    /// 创建时间（UTC Unix 毫秒）。
    pub created_at_ms: u64,
    /// 过期时间（UTC Unix 毫秒）；`None` 表示一直等待。
    pub expires_at_ms: Option<u64>,
}

/// 提交答案后的解决结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuestionResolveOutcome {
    /// 问题组不存在、已关闭或不属于当前会话/epoch。
    NotResolved,
    /// 进程内仍有工具在等待，已直接唤醒该工具。
    ResolvedLive,
    /// 从持久化记录恢复并完成回答，需要唤醒会话续跑 turn。
    ResolvedRecovered {
        /// 需要续跑的会话。
        session_id: String,
    },
}

impl QuestionResolveOutcome {
    /// 是否成功解决（无论实时还是恢复）。
    pub fn is_resolved(&self) -> bool {
        !matches!(self, Self::NotResolved)
    }
}
