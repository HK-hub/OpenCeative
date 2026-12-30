//! 默认目标管理服务：校验、状态迁移、CAS 持久化与 turn 记账。
//!
//! - `commands`：用户/模型命令（创建、状态更新、暂停、恢复）；
//! - `accounting`：turn 结束记账、预算/无进展/失败判定。

mod accounting;
mod commands;

use std::sync::Arc;

use oc_protocol::SessionGoal;

use crate::domain::repositories::GoalRepository;
use crate::harness::clock::{Clock, IdGenerator};

use super::error::GoalError;
use super::ports::{GoalFuture, GoalJudge, GoalManager};
use super::types::{GoalAgentUpdateRequest, GoalSetRequest, GoalTurnRecord};

/// 默认目标管理服务：状态机与 CAS 持久化全部经 [`GoalRepository`] 端口。
pub struct DefaultGoalManager {
    pub(super) repository: Arc<dyn GoalRepository>,
    pub(super) clock: Arc<dyn Clock>,
    pub(super) ids: Arc<dyn IdGenerator>,
    pub(super) judge: Option<Arc<dyn GoalJudge>>,
}

impl DefaultGoalManager {
    /// 使用仓储、时钟与 ID 生成器创建管理器。
    pub fn new(
        repository: Arc<dyn GoalRepository>,
        clock: Arc<dyn Clock>,
        ids: Arc<dyn IdGenerator>,
    ) -> Self {
        Self {
            repository,
            clock,
            ids,
            judge: None,
        }
    }

    /// 注入独立完成判定 judge。
    pub fn with_judge(mut self, judge: Arc<dyn GoalJudge>) -> Self {
        self.judge = Some(judge);
        self
    }
}

impl GoalManager for DefaultGoalManager {
    fn get(&self, session_id: &str) -> GoalFuture<'_, Result<Option<SessionGoal>, GoalError>> {
        let session_id = session_id.to_owned();
        Box::pin(async move { Ok(self.repository.get(&session_id).await?) })
    }

    fn set_user_goal(
        &self,
        request: GoalSetRequest,
    ) -> GoalFuture<'_, Result<SessionGoal, GoalError>> {
        Box::pin(async move { self.set_goal_inner(request, true).await })
    }

    fn create_agent_goal(
        &self,
        request: GoalSetRequest,
    ) -> GoalFuture<'_, Result<SessionGoal, GoalError>> {
        Box::pin(async move { self.set_goal_inner(request, false).await })
    }

    fn update_from_agent(
        &self,
        request: GoalAgentUpdateRequest,
    ) -> GoalFuture<'_, Result<SessionGoal, GoalError>> {
        Box::pin(async move { self.update_from_agent_inner(request).await })
    }

    fn pause(
        &self,
        session_id: &str,
        reason: &str,
    ) -> GoalFuture<'_, Result<Option<SessionGoal>, GoalError>> {
        let session_id = session_id.to_owned();
        let reason = reason.to_owned();
        Box::pin(async move { self.pause_inner(&session_id, &reason).await })
    }

    fn resume(&self, session_id: &str) -> GoalFuture<'_, Result<Option<SessionGoal>, GoalError>> {
        let session_id = session_id.to_owned();
        Box::pin(async move { self.resume_inner(&session_id).await })
    }

    fn clear(&self, session_id: &str) -> GoalFuture<'_, Result<bool, GoalError>> {
        let session_id = session_id.to_owned();
        Box::pin(async move { Ok(self.repository.clear(&session_id).await?) })
    }

    fn record_turn(
        &self,
        request: GoalTurnRecord,
    ) -> GoalFuture<'_, Result<super::types::GoalTurnDecision, GoalError>> {
        Box::pin(async move { self.record_turn_inner(request).await })
    }
}
