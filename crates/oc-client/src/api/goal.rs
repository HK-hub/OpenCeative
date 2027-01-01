//! 会话 Goal（目标）查询与控制的类型化方法。

use oc_protocol::{GoalControlParams, GoalGetParams, GoalResult, GoalSetParams, methods};

use crate::client::CoreClient;
use crate::error::ClientError;

impl CoreClient {
    /// 读取会话当前目标；不存在时返回 `goal = None`。
    pub async fn get_goal(
        &self,
        session_id: &str,
    ) -> Result<Option<oc_protocol::SessionGoal>, ClientError> {
        let result: GoalResult = self
            .call(
                methods::GOAL_GET,
                &GoalGetParams {
                    session_id: session_id.to_owned(),
                },
            )
            .await?;
        Ok(result.goal)
    }

    /// 设置或替换会话目标（需 controller 有效 epoch）。
    pub async fn set_goal(
        &self,
        session_id: &str,
        lease_epoch: u64,
        objective: String,
    ) -> Result<GoalResult, ClientError> {
        self.call(
            methods::GOAL_SET,
            &GoalSetParams {
                session_id: session_id.to_owned(),
                client_id: self.client_id().to_owned(),
                lease_epoch,
                objective,
                max_turns: None,
                token_budget: None,
                request_budget: None,
                active_time_budget_ms: None,
            },
        )
        .await
    }

    /// 暂停会话目标。
    pub async fn pause_goal(
        &self,
        session_id: &str,
        lease_epoch: u64,
    ) -> Result<GoalResult, ClientError> {
        self.call(
            methods::GOAL_PAUSE,
            &GoalControlParams {
                session_id: session_id.to_owned(),
                client_id: self.client_id().to_owned(),
                lease_epoch,
            },
        )
        .await
    }

    /// 恢复会话目标。
    pub async fn resume_goal(
        &self,
        session_id: &str,
        lease_epoch: u64,
    ) -> Result<GoalResult, ClientError> {
        self.call(
            methods::GOAL_RESUME,
            &GoalControlParams {
                session_id: session_id.to_owned(),
                client_id: self.client_id().to_owned(),
                lease_epoch,
            },
        )
        .await
    }

    /// 清除会话目标。
    pub async fn clear_goal(
        &self,
        session_id: &str,
        lease_epoch: u64,
    ) -> Result<GoalResult, ClientError> {
        self.call(
            methods::GOAL_CLEAR,
            &GoalControlParams {
                session_id: session_id.to_owned(),
                client_id: self.client_id().to_owned(),
                lease_epoch,
            },
        )
        .await
    }
}
