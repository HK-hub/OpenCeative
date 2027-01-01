//! Cron 定时任务领域类型：调度定义、运行记录、状态、草稿与 tick 统计。

/// 无法解析系统本地时区时使用的回退 IANA 时区。
pub const DEFAULT_CRON_TIMEZONE: &str = "UTC";
/// 未提供任务名称时使用的默认名称。
pub const DEFAULT_CRON_NAME: &str = "定时任务";
/// 从提示词首行派生默认任务名称时允许保留的最大字符数。
pub const DEFAULT_CRON_NAME_CHARS: usize = 60;
/// Cron 表达式允许的最大字符数。
pub const MAX_CRON_EXPRESSION_CHARS: usize = 256;
/// 定时任务名称允许的最大字符数。
pub const MAX_CRON_NAME_CHARS: usize = 120;
/// 定时任务提示词允许的最大字符数。
pub const MAX_CRON_PROMPT_CHARS: usize = 32_768;
/// 迟到槽位标记阈值：距计划触发时间达到该值即视为 `late`。
pub const LATE_AFTER_MS: u64 = 60_000;
/// 写入运行记录与调度摘要的最大错误字符数。
pub const MAX_CRON_ERROR_CHARS: usize = 500;
/// 工具列表展示提示词摘要时的最大字符数。
pub const MAX_CRON_PROMPT_PREVIEW_CHARS: usize = 60;

const STATUS_ACTIVE: &str = "active";
const STATUS_PAUSED: &str = "paused";
const STATUS_DONE: &str = "done";
const RUN_STATUS_RUNNING: &str = "running";
const RUN_STATUS_SUCCEEDED: &str = "succeeded";
const RUN_STATUS_FAILED: &str = "failed";
const RUN_STATUS_SKIPPED_BUSY: &str = "skipped_busy";
const RUN_STATUS_SKIPPED_MISSED: &str = "skipped_missed";
const RUN_STATUS_CANCELLED: &str = "cancelled";
const RUN_STATUS_INTERRUPTED: &str = "interrupted";
const OUTCOME_SUCCEEDED: &str = "succeeded";
const OUTCOME_FAILED: &str = "failed";
const OUTCOME_SKIPPED_BUSY: &str = "skipped_busy";
const OUTCOME_SKIPPED_MISSED: &str = "skipped_missed";
const OUTCOME_CANCELLED: &str = "cancelled";
const OUTCOME_EXPIRED: &str = "expired";

/// 调度定义状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CronStatus {
    /// 活跃，等待下一次触发。
    Active,
    /// 已暂停：不参与调度，可由用户恢复并重新计算下一次触发时间。
    Paused,
    /// 已完成、一次性触发结束或已过期。
    Done,
}

impl CronStatus {
    /// 转换为数据库稳定字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => STATUS_ACTIVE,
            Self::Paused => STATUS_PAUSED,
            Self::Done => STATUS_DONE,
        }
    }

    /// 从数据库字符串解析。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            STATUS_ACTIVE => Some(Self::Active),
            STATUS_PAUSED => Some(Self::Paused),
            STATUS_DONE => Some(Self::Done),
            _ => None,
        }
    }
}

/// 单次运行记录状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CronRunStatus {
    /// 已认领，正在注入或执行。
    Running,
    /// turn 正常完成。
    Succeeded,
    /// 注入失败或 turn 失败。
    Failed,
    /// 目标会话已有活动 turn，本次跳过。
    SkippedBusy,
    /// 迟到且关闭补跑，本次槽位跳过。
    SkippedMissed,
    /// 执行期间被取消。
    Cancelled,
    /// 进程重启时仍处于运行态，启动恢复标记。
    Interrupted,
}

impl CronRunStatus {
    /// 转换为数据库稳定字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => RUN_STATUS_RUNNING,
            Self::Succeeded => RUN_STATUS_SUCCEEDED,
            Self::Failed => RUN_STATUS_FAILED,
            Self::SkippedBusy => RUN_STATUS_SKIPPED_BUSY,
            Self::SkippedMissed => RUN_STATUS_SKIPPED_MISSED,
            Self::Cancelled => RUN_STATUS_CANCELLED,
            Self::Interrupted => RUN_STATUS_INTERRUPTED,
        }
    }

    /// 从数据库字符串解析。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            RUN_STATUS_RUNNING => Some(Self::Running),
            RUN_STATUS_SUCCEEDED => Some(Self::Succeeded),
            RUN_STATUS_FAILED => Some(Self::Failed),
            RUN_STATUS_SKIPPED_BUSY => Some(Self::SkippedBusy),
            RUN_STATUS_SKIPPED_MISSED => Some(Self::SkippedMissed),
            RUN_STATUS_CANCELLED => Some(Self::Cancelled),
            RUN_STATUS_INTERRUPTED => Some(Self::Interrupted),
            _ => None,
        }
    }

    /// 映射为调度定义上的最近结果；运行中与中断恢复不写调度结果。
    pub fn outcome(self) -> Option<CronOutcome> {
        match self {
            Self::Succeeded => Some(CronOutcome::Succeeded),
            Self::Failed => Some(CronOutcome::Failed),
            Self::SkippedBusy => Some(CronOutcome::SkippedBusy),
            Self::SkippedMissed => Some(CronOutcome::SkippedMissed),
            Self::Cancelled => Some(CronOutcome::Cancelled),
            Self::Running | Self::Interrupted => None,
        }
    }

    /// 是否为实际开始过 turn 的运行（成功、失败或取消）。
    pub fn is_attempted_execution(self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed | Self::Cancelled)
    }
}

/// 调度定义上的最近一次结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CronOutcome {
    /// 成功完成。
    Succeeded,
    /// 执行失败。
    Failed,
    /// 会话忙碌跳过。
    SkippedBusy,
    /// 迟到槽位跳过。
    SkippedMissed,
    /// 执行被取消。
    Cancelled,
    /// 超过 TTL 自动过期。
    Expired,
}

impl CronOutcome {
    /// 转换为数据库稳定字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Succeeded => OUTCOME_SUCCEEDED,
            Self::Failed => OUTCOME_FAILED,
            Self::SkippedBusy => OUTCOME_SKIPPED_BUSY,
            Self::SkippedMissed => OUTCOME_SKIPPED_MISSED,
            Self::Cancelled => OUTCOME_CANCELLED,
            Self::Expired => OUTCOME_EXPIRED,
        }
    }

    /// 从数据库字符串解析。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            OUTCOME_SUCCEEDED => Some(Self::Succeeded),
            OUTCOME_FAILED => Some(Self::Failed),
            OUTCOME_SKIPPED_BUSY => Some(Self::SkippedBusy),
            OUTCOME_SKIPPED_MISSED => Some(Self::SkippedMissed),
            OUTCOME_CANCELLED => Some(Self::Cancelled),
            OUTCOME_EXPIRED => Some(Self::Expired),
            _ => None,
        }
    }
}

/// 已持久化的定时任务定义。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronSchedule {
    /// 调度标识。
    pub id: String,
    /// 绑定并接收注入消息的会话。
    pub session_id: String,
    /// 会话所属项目。
    pub project_id: String,
    /// 任务名称。
    pub name: String,
    /// 5 字段 POSIX/Vixie cron 表达式。
    pub cron_expression: String,
    /// 规范化的 IANA 时区名。
    pub timezone: String,
    /// 到点后注入会话的提示词。
    pub prompt: String,
    /// 是否周期任务；`false` 为一次性任务。
    pub recurring: bool,
    /// 当前状态。
    pub status: CronStatus,
    /// 下一次计划触发时间，UTC Unix 毫秒；非活跃时为 `None`。
    pub next_run_at_ms: Option<u64>,
    /// 自动过期时间，UTC Unix 毫秒；`None` 表示不过期。
    pub expires_at_ms: Option<u64>,
    /// 最近一次实际执行完成时间，UTC Unix 毫秒。
    pub last_run_at_ms: Option<u64>,
    /// 最近一次槽位处理结果。
    pub last_outcome: Option<CronOutcome>,
    /// 最近一次失败原因；不包含密钥等敏感信息。
    pub last_error: Option<String>,
    /// 实际开始过 turn 的累计次数。
    pub run_count: u32,
    /// 创建时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
    /// 最近更新时间，UTC Unix 毫秒。
    pub updated_at_ms: u64,
}

/// 已持久化的单次运行记录（只追加，不覆盖历史）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronRun {
    /// 运行记录标识。
    pub id: String,
    /// 所属调度。
    pub schedule_id: String,
    /// 本次应触发的计划槽位时间，UTC Unix 毫秒。
    pub scheduled_for_ms: u64,
    /// 被认领并开始处理的时间，UTC Unix 毫秒。
    pub started_at_ms: u64,
    /// 进入终态的时间，UTC Unix 毫秒。
    pub finished_at_ms: Option<u64>,
    /// 运行状态。
    pub status: CronRunStatus,
    /// 计划槽位是否已迟到（距计划时间达到 [`LATE_AFTER_MS`]）。
    pub late: bool,
    /// 关联 turn 标识。
    pub turn_id: Option<String>,
    /// 关联 Agent run 标识。
    pub run_id: Option<String>,
    /// 失败原因；不包含密钥等敏感信息。
    pub error: Option<String>,
}

/// 创建定时任务的持久化草稿。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronDraft {
    /// 绑定会话。
    pub session_id: String,
    /// 会话所属项目。
    pub project_id: String,
    /// 任务名称。
    pub name: String,
    /// 5 字段 cron 表达式。
    pub cron_expression: String,
    /// 规范化 IANA 时区。
    pub timezone: String,
    /// 注入提示词。
    pub prompt: String,
    /// 是否周期任务。
    pub recurring: bool,
    /// 首次触发时间。
    pub next_run_at_ms: Option<u64>,
    /// 自动过期时间。
    pub expires_at_ms: Option<u64>,
    /// 创建时间。
    pub created_at_ms: u64,
}

/// 创建定时任务的应用层请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronCreateRequest {
    /// 绑定会话。
    pub session_id: String,
    /// 5 字段 cron 表达式。
    pub cron: String,
    /// 到点后注入的提示词。
    pub prompt: String,
    /// 是否周期任务。
    pub recurring: bool,
    /// 可选 IANA 时区；省略时使用系统本地时区。
    pub timezone: Option<String>,
    /// 可选任务名称；省略时从提示词首行派生。
    pub name: Option<String>,
}

/// 更新定时任务的应用层请求；仅更新提供的字段并重算下次触发。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronUpdateRequest {
    /// 绑定会话。
    pub session_id: String,
    /// 调度标识。
    pub schedule_id: String,
    /// 可选新 5 字段 cron 表达式。
    pub cron: Option<String>,
    /// 可选新提示词。
    pub prompt: Option<String>,
    /// 可选新周期标记。
    pub recurring: Option<bool>,
    /// 可选新 IANA 时区。
    pub timezone: Option<String>,
    /// 可选新名称。
    pub name: Option<String>,
}

/// 认领一个到期槽位时写入运行记录的起始信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronRunStart {
    /// 新运行记录标识。
    pub id: String,
    /// 所属调度。
    pub schedule_id: String,
    /// 计划槽位时间。
    pub scheduled_for_ms: u64,
    /// 认领时间。
    pub started_at_ms: u64,
    /// 是否迟到。
    pub late: bool,
}

/// 到期槽位的 CAS 状态迁移。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronScheduleTransition {
    /// 调度标识。
    pub schedule_id: String,
    /// 认领前预期的 `next_run_at_ms`，用于 CAS。
    pub expected_next_run_at_ms: u64,
    /// 推进后的下一次触发时间。
    pub next_run_at_ms: Option<u64>,
    /// 推进后的状态。
    pub next_status: CronStatus,
    /// 本次迁移时间。
    pub now_ms: u64,
}

/// 完成一次运行记录并回写调度摘要的输入。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronRunFinish {
    /// 运行记录标识。
    pub run_id: String,
    /// 所属调度。
    pub schedule_id: String,
    /// 终态状态。
    pub status: CronRunStatus,
    /// 完成时间。
    pub finished_at_ms: u64,
    /// 关联 turn 标识。
    pub turn_id: Option<String>,
    /// 关联 Agent run 标识。
    pub agent_run_id: Option<String>,
    /// 失败原因。
    pub error: Option<String>,
    /// 写入调度定义的最近结果。
    pub outcome: CronOutcome,
}

/// 单次 tick 的统计报告。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CronTickReport {
    /// 成功通过 CAS 认领并创建运行记录的调度数。
    pub claimed: usize,
    /// turn 正常完成数。
    pub succeeded: usize,
    /// 执行失败数。
    pub failed: usize,
    /// 目标会话忙碌跳过数。
    pub skipped_busy: usize,
    /// 迟到且关闭补跑而跳过数。
    pub skipped_missed: usize,
    /// 被取消数。
    pub cancelled: usize,
    /// 因 TTL 过期而标记为完成的调度数。
    pub expired: usize,
    /// 当前是否仍有到期槽位等待下一次 tick。
    pub has_more_due: bool,
}

/// 立即执行一次定时任务的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronRunNowOutcome {
    /// 执行状态。
    pub status: CronRunStatus,
    /// 关联 turn 标识。
    pub turn_id: Option<String>,
    /// 关联 run 标识。
    pub run_id: Option<String>,
    /// 失败原因。
    pub error: Option<String>,
}

impl CronTickReport {
    /// 按运行终态累计统计。
    pub(crate) fn record(&mut self, status: CronRunStatus) {
        match status {
            CronRunStatus::Succeeded => self.succeeded += 1,
            CronRunStatus::Failed => self.failed += 1,
            CronRunStatus::SkippedBusy => self.skipped_busy += 1,
            CronRunStatus::SkippedMissed => self.skipped_missed += 1,
            CronRunStatus::Cancelled => self.cancelled += 1,
            CronRunStatus::Running | CronRunStatus::Interrupted => {}
        }
    }
}
