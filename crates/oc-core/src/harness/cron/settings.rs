//! Cron 定时任务配置：开关、上限、并发、TTL、轮询间隔与补跑策略。

use serde::{Deserialize, Serialize};

/// 无人值守（Cron）turn 的审批策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnattendedApproval {
    /// 沿用宿主审批网关。
    Inherit,
    /// 拒绝所有需要人工审批的工具调用（默认，安全）。
    #[default]
    Deny,
    /// 自动允许所有需要人工审批的工具调用（仅显式配置启用）。
    Allow,
}

impl UnattendedApproval {
    /// 稳定配置值。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Inherit => "inherit",
            Self::Deny => "deny",
            Self::Allow => "allow",
        }
    }

    /// 解析稳定配置值；未知值返回 `None`。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "inherit" => Some(Self::Inherit),
            "deny" => Some(Self::Deny),
            "allow" => Some(Self::Allow),
            _ => None,
        }
    }
}

/// 默认活跃定时任务全局上限。
pub const DEFAULT_CRON_MAX_SCHEDULES: usize = 50;
/// 活跃定时任务全局上限的最大值。
pub const MAX_CRON_MAX_SCHEDULES: usize = 200;
/// 默认单次 tick 并发执行数。
pub const DEFAULT_CRON_MAX_CONCURRENT: usize = 2;
/// 单次 tick 并发执行数的最大值。
pub const MAX_CRON_MAX_CONCURRENT: usize = 8;
/// 默认周期任务自动过期天数。
pub const DEFAULT_CRON_MAX_AGE_DAYS: u32 = 30;
/// 周期任务自动过期天数的最大值（0 表示不过期）。
pub const MAX_CRON_MAX_AGE_DAYS: u32 = 3_650;
/// 调度 worker 默认最大休眠间隔（毫秒）。
pub const DEFAULT_CRON_POLL_INTERVAL_MS: u64 = 15_000;
/// 调度 worker 最大休眠间隔下限（毫秒）。
pub const MIN_CRON_POLL_INTERVAL_MS: u64 = 1_000;
/// 调度 worker 最大休眠间隔上限（毫秒）。
pub const MAX_CRON_POLL_INTERVAL_MS: u64 = 300_000;

/// Cron 调度设置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CronSettings {
    /// 是否启用定时任务工具与调度 worker。
    pub enabled: bool,
    /// 活跃定时任务全局上限。
    pub max_schedules: usize,
    /// 单次 tick 并发执行的定时任务上限。
    pub max_concurrent: usize,
    /// 周期任务自动过期天数（0 表示不过期）。
    pub max_age_days: u32,
    /// 调度 worker 最大休眠间隔（毫秒）；外部修改最长延迟该时间生效。
    pub poll_interval_ms: u64,
    /// 停机恢复后是否补跑一次过期槽位。
    pub catch_up: bool,
    /// Cron 注入 turn 无人值守时的审批策略。
    pub unattended_approval: UnattendedApproval,
}

impl Default for CronSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            max_schedules: DEFAULT_CRON_MAX_SCHEDULES,
            max_concurrent: DEFAULT_CRON_MAX_CONCURRENT,
            max_age_days: DEFAULT_CRON_MAX_AGE_DAYS,
            poll_interval_ms: DEFAULT_CRON_POLL_INTERVAL_MS,
            catch_up: true,
            unattended_approval: UnattendedApproval::Deny,
        }
    }
}

impl CronSettings {
    /// 校验范围。
    pub fn validate(&self) -> Result<(), String> {
        if self.max_schedules == 0 || self.max_schedules > MAX_CRON_MAX_SCHEDULES {
            return Err(format!(
                "cron.max_schedules 必须在 1..={MAX_CRON_MAX_SCHEDULES} 之间"
            ));
        }
        if self.max_concurrent == 0 || self.max_concurrent > MAX_CRON_MAX_CONCURRENT {
            return Err(format!(
                "cron.max_concurrent 必须在 1..={MAX_CRON_MAX_CONCURRENT} 之间"
            ));
        }
        if self.max_age_days > MAX_CRON_MAX_AGE_DAYS {
            return Err(format!(
                "cron.max_age_days 必须在 0..={MAX_CRON_MAX_AGE_DAYS} 之间"
            ));
        }
        if self.poll_interval_ms < MIN_CRON_POLL_INTERVAL_MS
            || self.poll_interval_ms > MAX_CRON_POLL_INTERVAL_MS
        {
            return Err(format!(
                "cron.poll_interval_ms 必须在 {MIN_CRON_POLL_INTERVAL_MS}..={MAX_CRON_POLL_INTERVAL_MS} 之间"
            ));
        }
        Ok(())
    }
}
