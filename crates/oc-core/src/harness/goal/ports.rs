//! Goal 管理器与续跑策略端口。

use std::future::Future;
use std::pin::Pin;

use oc_protocol::SessionGoal;
use serde::{Deserialize, Serialize};

use super::error::GoalError;
use super::settings::GoalSettings;
use super::types::{GoalAgentUpdateRequest, GoalSetRequest, GoalTurnDecision, GoalTurnRecord};
use crate::harness::execution::CancelToken;

/// 目标端口异步结果类型。
pub type GoalFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 会话目标管理端口：封装状态机、校验、CAS 持久化与 turn 记账。
pub trait GoalManager: Send + Sync {
    /// 读取会话当前目标。
    fn get(&self, session_id: &str) -> GoalFuture<'_, Result<Option<SessionGoal>, GoalError>>;
    /// 用户显式设置目标：替换任意旧目标并创建新的 active 目标。
    fn set_user_goal(
        &self,
        request: GoalSetRequest,
    ) -> GoalFuture<'_, Result<SessionGoal, GoalError>>;
    /// 模型创建目标：仅当无目标或已有 `complete` 目标时允许。
    fn create_agent_goal(
        &self,
        request: GoalSetRequest,
    ) -> GoalFuture<'_, Result<SessionGoal, GoalError>>;
    /// 模型更新状态：仅允许 `complete | blocked | paused`。
    fn update_from_agent(
        &self,
        request: GoalAgentUpdateRequest,
    ) -> GoalFuture<'_, Result<SessionGoal, GoalError>>;
    /// 用户暂停目标（仅 active 可暂停）；返回 `None` 表示未发生状态变化。
    fn pause(
        &self,
        session_id: &str,
        reason: &str,
    ) -> GoalFuture<'_, Result<Option<SessionGoal>, GoalError>>;
    /// 用户恢复目标并开启新窗口；返回 `None` 表示不可恢复或不存在。
    fn resume(&self, session_id: &str) -> GoalFuture<'_, Result<Option<SessionGoal>, GoalError>>;
    /// 清除目标；返回是否存在并删除。
    fn clear(&self, session_id: &str) -> GoalFuture<'_, Result<bool, GoalError>>;
    /// 记录一轮 turn 的用量与进展并自动执行状态迁移。
    fn record_turn(
        &self,
        request: GoalTurnRecord,
    ) -> GoalFuture<'_, Result<GoalTurnDecision, GoalError>>;
}

/// 目标续跑策略端口：决定记账后是否自动继续下一轮目标 turn。
///
/// 默认实现为“模型报告 + 主机状态机”；Claude Code/OpenCode/OpenClaw 风格的
/// 独立 LLM evaluator 可通过实现本端口接入，无需修改 driver。
pub trait GoalContinuationPolicy: Send + Sync {
    /// 根据记账结果与设置决定是否继续下一轮。
    fn should_continue(&self, decision: &GoalTurnDecision, settings: &GoalSettings) -> bool;
}

/// 目标完成判定请求。
pub struct GoalJudgeContext<'a> {
    /// 当前目标。
    pub goal: &'a SessionGoal,
    /// 模型报告完成时给出的理由。
    pub reason: &'a str,
}

/// 独立 judge 结论。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoalJudgeVerdict {
    /// 是否认可目标已完成。
    pub passed: bool,
    /// 可选理由。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// 目标完成独立判定端口；实现必须在输出不可解析或调用失败时 fail closed。
pub trait GoalJudge: Send + Sync {
    /// 判定模型报告的 complete 是否可信。
    fn judge<'a>(
        &'a self,
        context: GoalJudgeContext<'a>,
        cancel: CancelToken,
    ) -> GoalFuture<'a, Result<GoalJudgeVerdict, GoalError>>;
}
