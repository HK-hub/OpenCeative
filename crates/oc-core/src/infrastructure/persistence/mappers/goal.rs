//! 会话目标实体与协议值对象之间的双向转换。

use oc_protocol::{GoalStatus, SessionGoal};
use sea_orm::ActiveValue;

use super::common::{to_i64, to_u32, to_u64};
use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;

pub(crate) fn goal_to_model(
    session_id: &str,
    goal: &SessionGoal,
) -> entities::session_goal::ActiveModel {
    entities::session_goal::ActiveModel {
        session_id: ActiveValue::Set(session_id.to_owned()),
        goal_id: ActiveValue::Set(goal.goal_id.clone()),
        objective: ActiveValue::Set(goal.objective.clone()),
        status: ActiveValue::Set(goal.status.as_str().to_owned()),
        turn_count: ActiveValue::Set(i32::try_from(goal.turn_count).unwrap_or(i32::MAX)),
        max_turns: ActiveValue::Set(i32::try_from(goal.max_turns).unwrap_or(i32::MAX)),
        token_budget: ActiveValue::Set(goal.token_budget.map(to_i64)),
        tokens_used: ActiveValue::Set(to_i64(goal.tokens_used)),
        request_budget: ActiveValue::Set(goal.request_budget.map(to_i64)),
        requests_used: ActiveValue::Set(to_i64(goal.requests_used)),
        active_time_budget_ms: ActiveValue::Set(goal.active_time_budget_ms.map(to_i64)),
        active_time_ms: ActiveValue::Set(to_i64(goal.active_time_ms)),
        no_progress_turns: ActiveValue::Set(
            i32::try_from(goal.no_progress_turns).unwrap_or(i32::MAX),
        ),
        revision: ActiveValue::Set(to_i64(goal.revision)),
        last_reason: ActiveValue::Set(goal.last_reason.clone()),
        created_at_ms: ActiveValue::Set(to_i64(goal.created_at_ms)),
        updated_at_ms: ActiveValue::Set(to_i64(goal.updated_at_ms)),
    }
}

pub(crate) fn goal_from_model(
    model: entities::session_goal::Model,
) -> Result<SessionGoal, StoreError> {
    let status = GoalStatus::parse(&model.status)
        .ok_or_else(|| StoreError::InvalidData(format!("未知目标状态：{}", model.status)))?;
    Ok(SessionGoal {
        goal_id: model.goal_id,
        objective: model.objective,
        status,
        turn_count: to_u32(i64::from(model.turn_count)),
        max_turns: to_u32(i64::from(model.max_turns)),
        token_budget: model.token_budget.map(to_u64),
        tokens_used: to_u64(model.tokens_used),
        request_budget: model.request_budget.map(to_u64),
        requests_used: to_u64(model.requests_used),
        active_time_budget_ms: model.active_time_budget_ms.map(to_u64),
        active_time_ms: to_u64(model.active_time_ms),
        no_progress_turns: to_u32(i64::from(model.no_progress_turns)),
        revision: to_u64(model.revision),
        last_reason: model.last_reason,
        created_at_ms: to_u64(model.created_at_ms),
        updated_at_ms: to_u64(model.updated_at_ms),
    })
}
