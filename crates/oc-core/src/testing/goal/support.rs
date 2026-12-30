//! Goal 白盒测试共享夹具：内存仓储、管理器与请求构造。

use std::sync::{Arc, Mutex};

use oc_protocol::{GoalStatus, SessionGoal};

use crate::domain::error::StoreError;
use crate::domain::repositories::{GoalRepository, RepoFuture};
use crate::harness::clock::{ManualClock, UuidIdGenerator};
use crate::harness::goal::{
    DefaultGoalManager, GoalJudge, GoalManager, GoalSetRequest, GoalSettings, GoalTurnOutcome,
    GoalTurnRecord,
};

pub(super) const SESSION: &str = "session-goal";
pub(super) const NOW_MS: u64 = 1_700_000_000_000;

#[derive(Default)]
pub(super) struct MemoryGoalRepository {
    pub(super) goal: Mutex<Option<SessionGoal>>,
    pub(super) events: Mutex<Vec<String>>,
}

impl GoalRepository for MemoryGoalRepository {
    fn get(&self, _session_id: &str) -> RepoFuture<'_, Result<Option<SessionGoal>, StoreError>> {
        let goal = self
            .goal
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        Box::pin(async move { Ok(goal) })
    }

    fn put(
        &self,
        _session_id: &str,
        goal: SessionGoal,
        action: &str,
    ) -> RepoFuture<'_, Result<SessionGoal, StoreError>> {
        *self
            .goal
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(goal.clone());
        self.events
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(action.to_owned());
        Box::pin(async move { Ok(goal) })
    }

    fn update(
        &self,
        _session_id: &str,
        expected_revision: u64,
        goal: SessionGoal,
    ) -> RepoFuture<'_, Result<SessionGoal, StoreError>> {
        {
            let mut slot = self
                .goal
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            match slot.as_ref() {
                Some(current) if current.revision == expected_revision => {
                    *slot = Some(goal.clone());
                }
                _ => {
                    return Box::pin(async {
                        Err(StoreError::NotFound("目标版本冲突".to_owned()))
                    });
                }
            }
        }
        self.events
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push("updated".to_owned());
        Box::pin(async move { Ok(goal) })
    }

    fn clear(&self, _session_id: &str) -> RepoFuture<'_, Result<bool, StoreError>> {
        let removed = self
            .goal
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
            .is_some();
        if removed {
            self.events
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push("cleared".to_owned());
        }
        Box::pin(async move { Ok(removed) })
    }
}

pub(super) fn build_manager() -> (Arc<dyn GoalManager>, Arc<MemoryGoalRepository>) {
    build_manager_with_judge(None)
}

pub(super) fn build_manager_with_judge(
    judge: Option<Arc<dyn GoalJudge>>,
) -> (Arc<dyn GoalManager>, Arc<MemoryGoalRepository>) {
    let repository = Arc::new(MemoryGoalRepository::default());
    let mut manager = DefaultGoalManager::new(
        repository.clone(),
        Arc::new(ManualClock::new(NOW_MS)),
        Arc::new(UuidIdGenerator),
    );
    if let Some(judge) = judge {
        manager = manager.with_judge(judge);
    }
    (Arc::new(manager), repository)
}

pub(super) fn set_request(objective: &str, settings: GoalSettings) -> GoalSetRequest {
    GoalSetRequest {
        session_id: SESSION.to_owned(),
        objective: objective.to_owned(),
        max_turns: None,
        token_budget: None,
        request_budget: None,
        active_time_budget_ms: None,
        settings,
    }
}

pub(super) fn turn(
    progress: bool,
    tokens: u64,
    outcome: GoalTurnOutcome,
    settings: GoalSettings,
) -> GoalTurnRecord {
    GoalTurnRecord {
        session_id: SESSION.to_owned(),
        tokens_used: tokens,
        requests_used: 1,
        active_time_ms: 10,
        progress,
        outcome,
        settings,
    }
}

pub(super) fn sample_goal() -> SessionGoal {
    SessionGoal {
        goal_id: "g1".to_owned(),
        objective: "完成 <script> & 验证".to_owned(),
        status: GoalStatus::Active,
        turn_count: 2,
        max_turns: 10,
        token_budget: Some(500),
        tokens_used: 120,
        request_budget: Some(20),
        requests_used: 3,
        active_time_budget_ms: Some(60_000),
        active_time_ms: 1_500,
        no_progress_turns: 1,
        revision: 3,
        last_reason: None,
        created_at_ms: NOW_MS,
        updated_at_ms: NOW_MS,
    }
}
