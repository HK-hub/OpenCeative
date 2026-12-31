//! Goal 续跑与 Inbox 优先让出策略：外层续跑决策的唯一入口。

use oc_protocol::Session;
use tokio::sync::watch;

use crate::harness::goal::render_goal_continuation;
use crate::harness::settings::HarnessSettings;

use super::super::state_machine::StateMachineAgentLoop;
use super::super::turn_lifecycle::SingleTurnOutcome;

const GOAL_CONTINUATION_YIELDED_METRIC: &str = "goal.continuation.yielded";
const ATTR_REASON: &str = "reason";
const REASON_INBOX_PENDING: &str = "inbox_pending";
const REASON_INBOX_QUERY_FAILED: &str = "inbox_query_failed";

/// 计算下一轮 Goal 续跑提示；待处理用户 Inbox 优先于自治续跑。
///
/// - 目标记账后若策略不继续或已取消 → `None`；
/// - 存在 pending 用户消息 → 记录 `goal.continuation.yielded{reason=inbox_pending}`
///   并让出控制权，由 Inbox dispatcher 处理；
/// - Inbox 查询失败 → 记录 `inbox_query_failed` 并 fail closed 停止自动续跑。
pub(in crate::harness::driver) async fn next_goal_prompt(
    agent: &StateMachineAgentLoop,
    session: &Session,
    settings: &HarnessSettings,
    outcome: &SingleTurnOutcome,
    cancel: &watch::Receiver<bool>,
) -> Option<String> {
    let decision = agent.account_goal_turn(session, settings, outcome).await?;
    if !agent
        .goal_continuation
        .should_continue(&decision, &settings.goal)
        || *cancel.borrow()
    {
        return None;
    }
    match agent.inbox.count_pending(&session.id).await {
        Ok(0) => {}
        Ok(_) => {
            agent.telemetry.counter(
                GOAL_CONTINUATION_YIELDED_METRIC,
                1,
                &[(ATTR_REASON, REASON_INBOX_PENDING)],
            );
            return None;
        }
        Err(error) => {
            tracing::warn!(
                error = %error,
                session_id = %session.id,
                "读取待处理 Inbox 失败，停止目标自动续跑"
            );
            agent.telemetry.counter(
                GOAL_CONTINUATION_YIELDED_METRIC,
                1,
                &[(ATTR_REASON, REASON_INBOX_QUERY_FAILED)],
            );
            return None;
        }
    }
    decision.goal.as_ref().map(render_goal_continuation)
}
