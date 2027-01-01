//! 会话 runner 持久化端口：来源枚举与持久化 wake doorbell 契约。

use super::RepoFuture;
use crate::domain::error::StoreError;

/// 唤醒会话的来源；稳定字符串用于持久 doorbell 与遥测属性。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WakeSource {
    /// 持久化用户 Inbox 批次。
    Inbox,
    /// 后台任务完成通知。
    Background,
    /// 子代理完成通知。
    Subagent,
    /// Agent Teams 邮箱投递。
    Team,
    /// Cron 定时任务。
    Cron,
    /// 用户回答恢复后的续跑。
    QuestionResume,
    /// 事件触发任务注入。
    Event,
}

impl WakeSource {
    /// 稳定的数据库/事件字符串。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Inbox => "inbox",
            Self::Background => "background",
            Self::Subagent => "subagent",
            Self::Team => "team",
            Self::Cron => "cron",
            Self::QuestionResume => "question_resume",
            Self::Event => "event",
        }
    }

    /// 从持久化字符串解析来源。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "inbox" => Some(Self::Inbox),
            "background" => Some(Self::Background),
            "subagent" => Some(Self::Subagent),
            "team" => Some(Self::Team),
            "cron" => Some(Self::Cron),
            "question_resume" => Some(Self::QuestionResume),
            "event" => Some(Self::Event),
            _ => None,
        }
    }

    /// 会话忙碌时是否必须等待空闲后继续 drain。
    ///
    /// Inbox/Team 属于必须处理的排队工作；其他来源沿用“忙碌时由活动 turn
    /// 读取已注入消息”的既有语义，不额外开启并发或重复 turn。
    pub const fn waits_for_idle(self) -> bool {
        matches!(self, Self::Inbox | Self::Team | Self::Event)
    }

    /// 同批多来源并存时用于遥测/选择的高优先级数值。
    pub const fn priority(self) -> u8 {
        match self {
            Self::QuestionResume => 60,
            Self::Inbox => 50,
            Self::Team => 40,
            Self::Background => 30,
            Self::Subagent => 20,
            Self::Cron => 10,
            Self::Event => 15,
        }
    }
}

/// 会话 wake doorbell 仓储端口。
pub trait SessionRunnerRepository: Send + Sync {
    /// 幂等记录某会话存在未处理的唤醒来源。
    fn mark_wake(
        &self,
        session_id: &str,
        source: WakeSource,
        now_ms: u64,
    ) -> RepoFuture<'_, Result<(), StoreError>>;
    /// 列出一个会话当前未处理的唤醒来源（按来源稳定排序）。
    fn list_wakes(&self, session_id: &str) -> RepoFuture<'_, Result<Vec<WakeSource>, StoreError>>;
    /// 在同一事务中读取并清空一个会话的唤醒来源。
    fn take_wakes(&self, session_id: &str) -> RepoFuture<'_, Result<Vec<WakeSource>, StoreError>>;
    /// 列出存在未处理唤醒来源的会话（按会话 ID 排序）。
    fn list_wake_sessions(&self) -> RepoFuture<'_, Result<Vec<String>, StoreError>>;
}
