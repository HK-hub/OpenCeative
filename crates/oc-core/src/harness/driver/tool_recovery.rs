//! 未完成工具调用的合成结果文案与稳定状态。

use crate::constants::event_status;

const TOOL_OUTCOME_UNKNOWN_MESSAGE: &str =
    "工具调用已开始但结果未知（可能已产生副作用）；在重试或继续前请先核验外部状态。";
const TOOL_NOT_STARTED_MESSAGE: &str = "工具调用在开始前被中断，未执行。";

/// 返回合成工具结果的 `(status, content)`。
pub(super) fn synthetic_tool_result(started: bool) -> (&'static str, &'static str) {
    if started {
        (event_status::OUTCOME_UNKNOWN, TOOL_OUTCOME_UNKNOWN_MESSAGE)
    } else {
        (event_status::NOT_STARTED, TOOL_NOT_STARTED_MESSAGE)
    }
}
