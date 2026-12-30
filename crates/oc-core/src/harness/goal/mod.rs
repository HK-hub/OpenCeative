//! 会话目标（Goal）子系统：设置、状态机服务、续跑策略与提示词渲染。
//!
//! - `constants`：默认值、上限、原因文本与目标工具集合；
//! - `types`：请求、记账结果与决策类型；
//! - `settings`：`GoalSettings` 与范围校验；
//! - `error`：领域错误与设置错误；
//! - `ports`：`GoalManager` 与 `GoalContinuationPolicy` 端口；
//! - `manager/`：`DefaultGoalManager`（命令与记账）；
//! - `policy`：默认续跑策略 `ModelReportedContinuationPolicy`；
//! - `render` / `continuation`：上下文片段、续跑提示与不可信数据转义。

mod constants;
mod continuation;
mod error;
mod judge;
mod manager;
mod policy;
mod ports;
mod render;
mod settings;
mod types;

pub use constants::{
    DEFAULT_GOAL_BLOCKED_AFTER_TURNS, DEFAULT_GOAL_MAX_OBJECTIVE_CHARS, DEFAULT_GOAL_MAX_TURNS,
    DEFAULT_GOAL_NO_PROGRESS_TURNS, GOAL_TOOLS, MAX_GOAL_BLOCKED_AFTER_TURNS,
    MAX_GOAL_MAX_OBJECTIVE_CHARS, MAX_GOAL_NO_PROGRESS_TURNS, MAX_GOAL_REASON_CHARS,
    MAX_GOAL_TOKEN_BUDGET, MAX_GOAL_TURNS, MIN_GOAL_MAX_OBJECTIVE_CHARS, MIN_GOAL_TURNS,
    REASON_BUDGET_TOKEN, REASON_CANCELLED, REASON_COMPLETED, REASON_MAX_TURNS, REASON_NO_PROGRESS,
    REASON_PAUSED_BY_AGENT, REASON_TURN_FAILED, REASON_USER_PAUSED, is_goal_tool,
};
pub use continuation::render_goal_continuation;
pub use error::{GoalError, GoalSettingsError};
pub use judge::{NoopGoalJudge, ProviderGoalJudge, parse_goal_verdict};
pub use manager::DefaultGoalManager;
pub use policy::ModelReportedContinuationPolicy;
pub use ports::{
    GoalContinuationPolicy, GoalFuture, GoalJudge, GoalJudgeContext, GoalJudgeVerdict, GoalManager,
};
pub use render::{escape_untrusted, render_goal_context};
pub use settings::GoalSettings;
pub use types::{
    GoalAgentUpdateRequest, GoalSetRequest, GoalTurnDecision, GoalTurnOutcome, GoalTurnRecord,
};
