//! Goal 子系统默认值、上限、原因文本与工具集合常量。

use oc_protocol::tools;

/// 新建目标的默认轮次上限（对齐 Claude Code/OpenCode 的 50 轮）。
pub const DEFAULT_GOAL_MAX_TURNS: u32 = 50;
/// 轮次上限最小值。
pub const MIN_GOAL_TURNS: u32 = 1;
/// 轮次上限最大值。
pub const MAX_GOAL_TURNS: u32 = 200;
/// 目标描述默认最大字符数（对齐 Claude Code/Codex/OpenCode 的 4000 字符）。
pub const DEFAULT_GOAL_MAX_OBJECTIVE_CHARS: usize = 4000;
/// 目标描述最大字符数下限。
pub const MIN_GOAL_MAX_OBJECTIVE_CHARS: usize = 100;
/// 目标描述最大字符数上限。
pub const MAX_GOAL_MAX_OBJECTIVE_CHARS: usize = 8000;
/// 模型报告 blocked 所需的最少目标轮数（对齐 Codex/OpenCode 的 3 轮）。
pub const DEFAULT_GOAL_BLOCKED_AFTER_TURNS: u32 = 3;
/// blocked 轮次门槛上限。
pub const MAX_GOAL_BLOCKED_AFTER_TURNS: u32 = 20;
/// 连续无进展轮数默认暂停阈值。
pub const DEFAULT_GOAL_NO_PROGRESS_TURNS: u32 = 3;
/// 连续无进展轮数阈值上限。
pub const MAX_GOAL_NO_PROGRESS_TURNS: u32 = 20;
/// token 预算允许的最大值，防止溢出与无意义配置。
pub const MAX_GOAL_TOKEN_BUDGET: u64 = 1_000_000_000_000;
/// 模型请求预算允许的最大值。
pub const MAX_GOAL_REQUEST_BUDGET: u64 = 1_000_000;
/// 活跃时间预算允许的最大值（7 天，毫秒）。
pub const MAX_GOAL_ACTIVE_TIME_BUDGET_MS: u64 = 7 * 24 * 60 * 60 * 1_000;
/// 状态原因最大字符数。
pub const MAX_GOAL_REASON_CHARS: usize = 500;

/// 用户主动暂停原因。
pub const REASON_USER_PAUSED: &str = "user_paused";
/// turn 被取消后自动暂停原因。
pub const REASON_CANCELLED: &str = "cancelled";
/// turn 失败后自动暂停原因。
pub const REASON_TURN_FAILED: &str = "turn_failed";
/// 模型报告完成时的默认原因。
pub const REASON_COMPLETED: &str = "completed";
/// 模型报告暂停时的默认原因。
pub const REASON_PAUSED_BY_AGENT: &str = "paused_by_agent";
/// token 预算耗尽原因。
pub const REASON_BUDGET_TOKEN: &str = "budget_limited:token";
/// 模型请求预算耗尽原因。
pub const REASON_BUDGET_REQUESTS: &str = "budget_limited:requests";
/// 活跃时间预算耗尽原因。
pub const REASON_BUDGET_ACTIVE_TIME: &str = "budget_limited:active_time";
/// 上游账户用量/配额耗尽原因。
pub const REASON_USAGE_LIMITED: &str = "usage_limited:provider";
/// 达到轮次上限原因。
pub const REASON_MAX_TURNS: &str = "paused:max_turns";
/// 连续无进展暂停原因。
pub const REASON_NO_PROGRESS: &str = "paused:no_progress";

/// 目标工具集合：仅顶层会话可见/可调用，子代理会话隐藏并由工具拒绝。
pub const GOAL_TOOLS: [&str; 3] = [tools::GET_GOAL, tools::CREATE_GOAL, tools::UPDATE_GOAL];

/// 判断工具名是否属于目标工具集合。
pub fn is_goal_tool(name: &str) -> bool {
    GOAL_TOOLS.contains(&name)
}
