//! Agent Teams 配置：开关、成员上限、单轮模型调用预算与消息长度上限。

use serde::{Deserialize, Serialize};

/// 默认单个团队允许的队友数量上限（不含 lead）。
pub const DEFAULT_TEAM_MAX_MEMBERS: usize = 8;
/// 单个团队队友数量硬上限。
pub const MAX_TEAM_MAX_MEMBERS: usize = 16;
/// 默认单个队友每轮模型调用上限。
pub const DEFAULT_TEAM_MAX_MODEL_CALLS: u32 = 16;
/// 单个队友每轮模型调用硬上限。
pub const MAX_TEAM_MAX_MODEL_CALLS: u32 = 64;
/// 默认单条团队消息最大字符数。
pub const DEFAULT_TEAM_MAX_MESSAGE_CHARS: usize = 16_000;
/// 单条团队消息最小字符数。
pub const MIN_TEAM_MAX_MESSAGE_CHARS: usize = 256;
/// 单条团队消息硬上限。
pub const MAX_TEAM_MAX_MESSAGE_CHARS: usize = 65_536;
/// 默认 teammate 审批冒泡开关。
pub const DEFAULT_TEAM_PERMISSION_BUBBLING: bool = true;
/// 默认协作式关闭宽限毫秒数。
pub const DEFAULT_TEAM_SHUTDOWN_GRACE_MS: u64 = 30_000;
/// 协作式关闭宽限最小毫秒数。
pub const MIN_TEAM_SHUTDOWN_GRACE_MS: u64 = 100;
/// 协作式关闭宽限硬上限。
pub const MAX_TEAM_SHUTDOWN_GRACE_MS: u64 = 600_000;
/// 默认计划审批超时毫秒数（10 分钟）。
pub const DEFAULT_TEAM_PLAN_APPROVAL_TIMEOUT_MS: u64 = 600_000;
/// 计划审批超时最小毫秒数。
pub const MIN_TEAM_PLAN_APPROVAL_TIMEOUT_MS: u64 = 100;
/// 计划审批超时硬上限（1 小时）。
pub const MAX_TEAM_PLAN_APPROVAL_TIMEOUT_MS: u64 = 3_600_000;
/// 默认 teammate 空闲时自动认领可执行任务。
pub const DEFAULT_TEAM_AUTO_CLAIM_TASKS: bool = true;
/// 默认 teammate 空闲轮询间隔毫秒数（5 秒）。
pub const DEFAULT_TEAM_IDLE_POLL_MS: u64 = 5_000;
/// 空闲轮询最小间隔毫秒数。
pub const MIN_TEAM_IDLE_POLL_MS: u64 = 100;
/// 空闲轮询最大间隔毫秒数。
pub const MAX_TEAM_IDLE_POLL_MS: u64 = 60_000;

/// Agent Teams 运行设置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamSettings {
    /// 是否启用团队工具与队友 worker。
    pub enabled: bool,
    /// 单个团队允许的队友数量上限（不含 lead）。
    pub max_members: usize,
    /// 单个队友每轮 turn 的模型调用上限。
    pub max_model_calls: u32,
    /// 团队邮箱单条消息最大字符数。
    pub max_message_chars: usize,
    /// 是否把 teammate 审批请求冒泡到 lead 会话的人类审批通道。
    pub permission_bubbling: bool,
    /// 协作式关闭等待 teammate 响应的宽限毫秒数。
    pub shutdown_grace_ms: u64,
    /// 计划审批请求有效期毫秒数。
    pub plan_approval_timeout_ms: u64,
    /// 空闲时是否自动认领任务板上的可执行任务。
    pub auto_claim_tasks: bool,
    /// 空闲时轮询任务板与邮箱的间隔毫秒数。
    pub idle_poll_ms: u64,
}

impl Default for TeamSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            max_members: DEFAULT_TEAM_MAX_MEMBERS,
            max_model_calls: DEFAULT_TEAM_MAX_MODEL_CALLS,
            max_message_chars: DEFAULT_TEAM_MAX_MESSAGE_CHARS,
            permission_bubbling: DEFAULT_TEAM_PERMISSION_BUBBLING,
            shutdown_grace_ms: DEFAULT_TEAM_SHUTDOWN_GRACE_MS,
            plan_approval_timeout_ms: DEFAULT_TEAM_PLAN_APPROVAL_TIMEOUT_MS,
            auto_claim_tasks: DEFAULT_TEAM_AUTO_CLAIM_TASKS,
            idle_poll_ms: DEFAULT_TEAM_IDLE_POLL_MS,
        }
    }
}

impl TeamSettings {
    /// 校验范围。
    pub fn validate(&self) -> Result<(), String> {
        if self.max_members == 0 || self.max_members > MAX_TEAM_MAX_MEMBERS {
            return Err(format!(
                "team.max_members 必须在 1..={MAX_TEAM_MAX_MEMBERS} 之间"
            ));
        }
        if self.max_model_calls == 0 || self.max_model_calls > MAX_TEAM_MAX_MODEL_CALLS {
            return Err(format!(
                "team.max_model_calls 必须在 1..={MAX_TEAM_MAX_MODEL_CALLS} 之间"
            ));
        }
        if self.max_message_chars < MIN_TEAM_MAX_MESSAGE_CHARS
            || self.max_message_chars > MAX_TEAM_MAX_MESSAGE_CHARS
        {
            return Err(format!(
                "team.max_message_chars 必须在 {MIN_TEAM_MAX_MESSAGE_CHARS}..={MAX_TEAM_MAX_MESSAGE_CHARS} 之间"
            ));
        }
        if self.shutdown_grace_ms < MIN_TEAM_SHUTDOWN_GRACE_MS
            || self.shutdown_grace_ms > MAX_TEAM_SHUTDOWN_GRACE_MS
        {
            return Err(format!(
                "team.shutdown_grace_ms 必须在 {MIN_TEAM_SHUTDOWN_GRACE_MS}..={MAX_TEAM_SHUTDOWN_GRACE_MS} 之间"
            ));
        }
        if self.plan_approval_timeout_ms < MIN_TEAM_PLAN_APPROVAL_TIMEOUT_MS
            || self.plan_approval_timeout_ms > MAX_TEAM_PLAN_APPROVAL_TIMEOUT_MS
        {
            return Err(format!(
                "team.plan_approval_timeout_ms 必须在 {MIN_TEAM_PLAN_APPROVAL_TIMEOUT_MS}..={MAX_TEAM_PLAN_APPROVAL_TIMEOUT_MS} 之间"
            ));
        }
        if self.idle_poll_ms < MIN_TEAM_IDLE_POLL_MS || self.idle_poll_ms > MAX_TEAM_IDLE_POLL_MS {
            return Err(format!(
                "team.idle_poll_ms 必须在 {MIN_TEAM_IDLE_POLL_MS}..={MAX_TEAM_IDLE_POLL_MS} 之间"
            ));
        }
        Ok(())
    }
}
