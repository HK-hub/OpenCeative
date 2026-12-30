//! 目标命令：创建、状态更新、暂停与恢复的校验和 CAS 持久化。

use oc_protocol::{GoalStatus, SessionGoal};

use crate::constants::goal_action;
use crate::domain::error::StoreError;

use super::super::constants::{
    MAX_GOAL_ACTIVE_TIME_BUDGET_MS, MAX_GOAL_REASON_CHARS, MAX_GOAL_REQUEST_BUDGET,
    MAX_GOAL_TOKEN_BUDGET, MAX_GOAL_TURNS, REASON_COMPLETED, REASON_PAUSED_BY_AGENT,
    REASON_USER_PAUSED,
};
use super::super::error::GoalError;
use super::super::ports::GoalJudgeContext;
use super::super::settings::GoalSettings;
use super::super::types::{GoalAgentUpdateRequest, GoalSetRequest};
use super::DefaultGoalManager;

impl DefaultGoalManager {
    pub(super) async fn set_goal_inner(
        &self,
        request: GoalSetRequest,
        replace_any: bool,
    ) -> Result<SessionGoal, GoalError> {
        if !request.settings.enabled {
            return Err(GoalError::Disabled);
        }
        let objective =
            validate_objective(&request.objective, request.settings.max_objective_chars)?;
        let max_turns = validate_max_turns(request.max_turns, &request.settings)?;
        let token_budget = validate_token_budget(request.token_budget)?;
        let request_budget = validate_request_budget(
            request
                .request_budget
                .or(Some(request.settings.max_requests).filter(|value| *value > 0)),
        )?;
        let active_time_budget_ms = validate_active_time_budget(
            request
                .active_time_budget_ms
                .or(Some(request.settings.max_active_time_ms).filter(|value| *value > 0)),
        )?;
        let existing = self.repository.get(&request.session_id).await?;
        if !replace_any
            && let Some(current) = &existing
            && current.status != GoalStatus::Complete
        {
            return Err(GoalError::AlreadyActive(current.status.as_str().to_owned()));
        }
        let action = if existing.is_some() {
            goal_action::REPLACED
        } else {
            goal_action::CREATED
        };
        let now = self.clock.now_ms();
        let goal = SessionGoal {
            goal_id: self.ids.new_id(),
            objective,
            status: GoalStatus::Active,
            turn_count: 0,
            max_turns,
            token_budget,
            tokens_used: 0,
            request_budget,
            requests_used: 0,
            active_time_budget_ms,
            active_time_ms: 0,
            no_progress_turns: 0,
            revision: 1,
            last_reason: None,
            created_at_ms: now,
            updated_at_ms: now,
        };
        self.repository
            .put(&request.session_id, goal, action)
            .await
            .map_err(map_store_error)
    }

    pub(super) async fn update_from_agent_inner(
        &self,
        request: GoalAgentUpdateRequest,
    ) -> Result<SessionGoal, GoalError> {
        if !request.settings.enabled {
            return Err(GoalError::Disabled);
        }
        if !matches!(
            request.status,
            GoalStatus::Complete | GoalStatus::Blocked | GoalStatus::Paused
        ) {
            return Err(GoalError::InvalidArguments(
                "update_goal 仅允许 complete/blocked/paused".to_owned(),
            ));
        }
        let current = self
            .repository
            .get(&request.session_id)
            .await?
            .ok_or(GoalError::NotFound)?;
        if current.status != GoalStatus::Active {
            return Err(GoalError::InvalidTransition {
                from: current.status.as_str(),
                to: request.status.as_str(),
            });
        }
        if request.status == GoalStatus::Blocked {
            let reason = request.reason.as_deref().unwrap_or_default().trim();
            if reason.is_empty() {
                return Err(GoalError::InvalidArguments(
                    "blocked 必须提供非空 reason".to_owned(),
                ));
            }
            if current.turn_count < request.settings.blocked_after_turns {
                return Err(GoalError::BlockedTooEarly {
                    turns: current.turn_count,
                    required: request.settings.blocked_after_turns,
                });
            }
        }
        let default_reason = match request.status {
            GoalStatus::Complete => REASON_COMPLETED,
            GoalStatus::Paused | GoalStatus::Blocked => REASON_PAUSED_BY_AGENT,
            GoalStatus::Active | GoalStatus::BudgetLimited | GoalStatus::UsageLimited => {
                return Err(GoalError::InvalidArguments(
                    "update_goal 仅允许 complete/blocked/paused".to_owned(),
                ));
            }
        };
        let reason = normalize_reason(request.reason.as_deref(), default_reason)?;
        if request.status == GoalStatus::Complete
            && let Some(judge) = self.judge.as_ref()
        {
            let (_tx, cancel) = tokio::sync::watch::channel(false);
            let verdict = judge
                .judge(
                    GoalJudgeContext {
                        goal: &current,
                        reason: &reason,
                    },
                    cancel,
                )
                .await
                .map_err(|error| match error {
                    GoalError::Store(error) => GoalError::Store(error),
                    other => GoalError::Judge(other.to_string()),
                })?;
            if !verdict.passed {
                return Err(GoalError::JudgeRejected(
                    verdict
                        .reason
                        .unwrap_or_else(|| "judge 未给出理由".to_owned()),
                ));
            }
        }
        let updated = SessionGoal {
            status: request.status,
            revision: current.revision.saturating_add(1),
            last_reason: Some(reason),
            updated_at_ms: self.clock.now_ms(),
            ..current.clone()
        };
        self.repository
            .update(&request.session_id, current.revision, updated.clone())
            .await
            .map_err(map_store_error)?;
        Ok(updated)
    }

    pub(super) async fn pause_inner(
        &self,
        session_id: &str,
        reason: &str,
    ) -> Result<Option<SessionGoal>, GoalError> {
        let Some(current) = self.repository.get(session_id).await? else {
            return Ok(None);
        };
        if current.status != GoalStatus::Active {
            return Ok(None);
        }
        let reason = normalize_reason(Some(reason), REASON_USER_PAUSED)?;
        let updated = SessionGoal {
            status: GoalStatus::Paused,
            revision: current.revision.saturating_add(1),
            last_reason: Some(reason),
            updated_at_ms: self.clock.now_ms(),
            ..current.clone()
        };
        self.repository
            .update(session_id, current.revision, updated.clone())
            .await
            .map_err(map_store_error)?;
        Ok(Some(updated))
    }

    pub(super) async fn resume_inner(
        &self,
        session_id: &str,
    ) -> Result<Option<SessionGoal>, GoalError> {
        let Some(current) = self.repository.get(session_id).await? else {
            return Ok(None);
        };
        if !current.status.is_resumable() {
            return Ok(None);
        }
        let reset_usage = matches!(
            current.status,
            GoalStatus::BudgetLimited | GoalStatus::UsageLimited
        );
        let updated = SessionGoal {
            status: GoalStatus::Active,
            turn_count: 0,
            no_progress_turns: 0,
            tokens_used: if reset_usage { 0 } else { current.tokens_used },
            requests_used: if reset_usage {
                0
            } else {
                current.requests_used
            },
            active_time_ms: if reset_usage {
                0
            } else {
                current.active_time_ms
            },
            revision: current.revision.saturating_add(1),
            last_reason: None,
            updated_at_ms: self.clock.now_ms(),
            ..current.clone()
        };
        self.repository
            .update(session_id, current.revision, updated.clone())
            .await
            .map_err(map_store_error)?;
        Ok(Some(updated))
    }
}

fn validate_objective(raw: &str, max_chars: usize) -> Result<String, GoalError> {
    let objective = raw.trim();
    if objective.is_empty() {
        return Err(GoalError::InvalidObjective("目标描述不能为空".to_owned()));
    }
    let chars = objective.chars().count();
    if chars > max_chars {
        return Err(GoalError::InvalidObjective(format!(
            "目标描述不能超过 {max_chars} 个字符（当前 {chars}）"
        )));
    }
    if objective
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(GoalError::InvalidObjective(
            "目标描述包含非法控制字符".to_owned(),
        ));
    }
    Ok(objective.to_owned())
}

fn validate_max_turns(provided: Option<u32>, settings: &GoalSettings) -> Result<u32, GoalError> {
    match provided {
        Some(value) if (1..=MAX_GOAL_TURNS).contains(&value) => Ok(value),
        Some(_) => Err(GoalError::InvalidArguments(format!(
            "max_turns 必须在 1..={MAX_GOAL_TURNS} 之间"
        ))),
        None => Ok(settings.max_turns),
    }
}

fn validate_token_budget(provided: Option<u64>) -> Result<Option<u64>, GoalError> {
    match provided {
        Some(0) => Err(GoalError::InvalidArguments(
            "token_budget 必须大于 0".to_owned(),
        )),
        Some(value) if value > MAX_GOAL_TOKEN_BUDGET => Err(GoalError::InvalidArguments(format!(
            "token_budget 不能超过 {MAX_GOAL_TOKEN_BUDGET}"
        ))),
        other => Ok(other),
    }
}

fn validate_request_budget(provided: Option<u64>) -> Result<Option<u64>, GoalError> {
    match provided {
        Some(0) => Err(GoalError::InvalidArguments(
            "request_budget 必须大于 0".to_owned(),
        )),
        Some(value) if value > MAX_GOAL_REQUEST_BUDGET => Err(GoalError::InvalidArguments(
            format!("request_budget 不能超过 {MAX_GOAL_REQUEST_BUDGET}"),
        )),
        other => Ok(other),
    }
}

fn validate_active_time_budget(provided: Option<u64>) -> Result<Option<u64>, GoalError> {
    match provided {
        Some(0) => Err(GoalError::InvalidArguments(
            "active_time_budget_ms 必须大于 0".to_owned(),
        )),
        Some(value) if value > MAX_GOAL_ACTIVE_TIME_BUDGET_MS => Err(GoalError::InvalidArguments(
            format!("active_time_budget_ms 不能超过 {MAX_GOAL_ACTIVE_TIME_BUDGET_MS}"),
        )),
        other => Ok(other),
    }
}

fn normalize_reason(raw: Option<&str>, default: &str) -> Result<String, GoalError> {
    let reason = raw.unwrap_or_default().trim();
    if reason.is_empty() {
        return Ok(default.to_owned());
    }
    if reason.chars().count() > MAX_GOAL_REASON_CHARS {
        return Err(GoalError::InvalidArguments(format!(
            "reason 不能超过 {MAX_GOAL_REASON_CHARS} 个字符"
        )));
    }
    if reason.chars().any(char::is_control) {
        return Err(GoalError::InvalidArguments(
            "reason 不能包含控制字符".to_owned(),
        ));
    }
    Ok(reason.to_owned())
}

fn map_store_error(error: StoreError) -> GoalError {
    match error {
        StoreError::NotFound(message) => GoalError::Conflict(message),
        other => GoalError::Store(other),
    }
}
