//! Agent Teams 领域错误。

use crate::domain::error::StoreError;

/// 团队创建、消息投递与管理错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TeamError {
    /// 配置禁用团队功能。
    #[error("Agent Teams 功能未启用")]
    Disabled,
    /// 请求参数无效（空名称、空消息、超长等）。
    #[error("团队请求无效：{0}")]
    InvalidRequest(String),
    /// 只有顶层会话可以创建团队。
    #[error("只有顶层会话可以创建团队：{0}")]
    RootSessionRequired(String),
    /// 只有 lead 可以创建 teammate。
    #[error("只有团队 lead 可以创建 teammate：{0}")]
    LeadRequired(String),
    /// 使用了保留名称。
    #[error("成员名称是保留名称：{0}")]
    ReservedName(String),
    /// 成员名称已被占用。
    #[error("成员名称已存在：{0}")]
    NameTaken(String),
    /// 团队人数达到上限。
    #[error("团队成员数量已达上限（{0}）")]
    MemberLimit(usize),
    /// 当前会话不属于任何团队。
    #[error("当前会话不属于任何团队")]
    NoTeam,
    /// 会话不属于该团队。
    #[error("会话不属于该团队：{0}")]
    NotInTeam(String),
    /// 目标成员不存在。
    #[error("团队成员不存在：{0}")]
    UnknownRecipient(String),
    /// 不能向自己发送消息。
    #[error("不能向自己发送消息")]
    CannotMessageSelf,
    /// 目标成员当前非活跃（失败/已取消）。
    #[error("团队成员当前不可接收消息：{0}")]
    MemberNotActive(String),
    /// 会话不存在。
    #[error("会话不存在：{0}")]
    SessionNotFound(String),
    /// 当前会话已有活动 turn 且无法立即驱动队友轮次。
    #[error("会话已有活动 turn：{0}")]
    ActiveTurn(String),
    /// 操作被取消信号中止。
    #[error("团队操作已取消")]
    Cancelled,
    /// 团队协议请求不存在。
    #[error("团队协议请求不存在：{0}")]
    RequestNotFound(String),
    /// 同目标同类别已有待处理请求。
    #[error("同目标已存在待处理的团队协议请求")]
    RequestPending,
    /// 团队协议请求已失效或等待方已退出。
    #[error("团队协议请求已失效或不再等待：{0}")]
    RequestNotPending(String),
    /// 团队协议请求已超过有效期。
    #[error("团队协议请求已过期：{0}")]
    RequestExpired(String),
    /// 存储层错误。
    #[error("存储错误：{0}")]
    Store(String),
    /// 内部不变量错误。
    #[error("内部错误：{0}")]
    Internal(String),
}

impl From<StoreError> for TeamError {
    fn from(error: StoreError) -> Self {
        Self::Store(error.to_string())
    }
}
