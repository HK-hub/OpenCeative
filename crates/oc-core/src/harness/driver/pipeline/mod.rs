//! Turn 编排流水线：显式串联准备、启动、循环与收尾阶段，并承载目标续跑外层循环。
//!
//! 流水线只编排既有端口与阶段实现，不复制 `AgentRun` 状态机语义；每个阶段以
//! `StageTimer` 上报 `turn.stage.duration_ms` 与 `turn.stage` span，成功/取消/失败
//! 路径都必须结束计时。

mod cycle;
mod prepare;
pub(super) mod stage;
mod turn_run;

use oc_agent::{AgentRun, AgentRunConfig};
use oc_protocol::{MessageAttachment, Session, TurnStartResult};
use tokio::sync::watch;

use crate::harness::budget::BudgetLimits;
use crate::harness::error::HarnessError;
use crate::harness::goal::render_goal_continuation;
use crate::harness::settings::HarnessSettings;

use super::state_machine::StateMachineAgentLoop;
use super::turn_lifecycle::{SingleTurnOutcome, TurnInvocation};
use super::types::TurnIdentifiers;
use stage::{StageTimer, TurnStage};
use turn_run::SingleTurnRequest;

pub(super) const TURN_SPAN: &str = "turn";
pub(super) const TURN_LATENCY_METRIC: &str = "turn.latency_ms";
const GOAL_CONTINUATION_YIELDED_METRIC: &str = "goal.continuation.yielded";
const ATTR_REASON: &str = "reason";
const REASON_INBOX_PENDING: &str = "inbox_pending";
const REASON_INBOX_QUERY_FAILED: &str = "inbox_query_failed";

/// 单次 Turn 请求的编排器。
pub(super) struct TurnPipeline<'a> {
    pub(super) agent: &'a StateMachineAgentLoop,
}

impl<'a> TurnPipeline<'a> {
    /// 以目标 Loop 创建流水线。
    pub(super) fn new(agent: &'a StateMachineAgentLoop) -> Self {
        Self { agent }
    }

    /// 执行一次 Turn 请求；目标续跑在单轮完成后按策略继续。
    pub(super) async fn run(
        &self,
        session_id: &str,
        invocation: TurnInvocation,
        cancel: watch::Receiver<bool>,
    ) -> Result<TurnStartResult, HarnessError> {
        let timer = StageTimer::start(self.agent, TurnStage::Prepare);
        let mut prepared = match self.prepare(session_id, invocation).await {
            Ok(prepared) => {
                timer.finish_ok();
                prepared
            }
            Err(error) => {
                timer.finish_error(error.failure_code());
                return Err(error);
            }
        };
        loop {
            let prompt = prepared.pending_prompt.take();
            let attachments = std::mem::take(&mut prepared.pending_attachments);
            let identifiers = prepared.pending_identifiers.take();
            let from_inbox = prepared.pending_from_inbox;
            let outcome = self
                .run_single_turn(SingleTurnRequest {
                    session: &prepared.session,
                    settings: &prepared.settings,
                    allowed_tools: prepared.allowed_tools.clone(),
                    cwd: &prepared.cwd,
                    prompt,
                    attachments,
                    from_inbox,
                    model_policy: prepared.model_policy.clone(),
                    identifiers,
                    cancel: cancel.clone(),
                })
                .await;
            prepared.pending_from_inbox = false;
            let Some(next_prompt) = self
                .next_goal_prompt(&prepared.session, &prepared.settings, &outcome, &cancel)
                .await
            else {
                return outcome.result;
            };
            prepared.pending_prompt = Some(next_prompt);
        }
    }

    async fn next_goal_prompt(
        &self,
        session: &Session,
        settings: &HarnessSettings,
        outcome: &SingleTurnOutcome,
        cancel: &watch::Receiver<bool>,
    ) -> Option<String> {
        let decision = self
            .agent
            .account_goal_turn(session, settings, outcome)
            .await?;
        if !self
            .agent
            .goal_continuation
            .should_continue(&decision, &settings.goal)
            || *cancel.borrow()
        {
            return None;
        }
        match self.agent.inbox.count_pending(&session.id).await {
            Ok(0) => {}
            Ok(_) => {
                self.agent.telemetry.counter(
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
                self.agent.telemetry.counter(
                    GOAL_CONTINUATION_YIELDED_METRIC,
                    1,
                    &[(ATTR_REASON, REASON_INBOX_QUERY_FAILED)],
                );
                return None;
            }
        }
        decision.goal.as_ref().map(render_goal_continuation)
    }

    pub(super) fn init_run(
        &self,
        session_id: &str,
        settings: &HarnessSettings,
        identifiers: Option<TurnIdentifiers>,
    ) -> Result<(String, String, AgentRun, BudgetLimits), HarnessError> {
        let TurnIdentifiers { run_id, turn_id } = identifiers.unwrap_or_else(|| TurnIdentifiers {
            run_id: self.agent.ids.new_id(),
            turn_id: self.agent.ids.new_id(),
        });
        let config = AgentRunConfig::from_settings(&run_id, session_id, &turn_id, &settings.agent)?;
        let limits = BudgetLimits::from_agent_settings(&settings.agent);
        Ok((run_id, turn_id, AgentRun::new(config), limits))
    }
}

pub(super) fn validate_attachments(attachments: &[MessageAttachment]) -> Result<(), HarnessError> {
    for attachment in attachments {
        attachment
            .validate()
            .map_err(HarnessError::InvalidAttachment)?;
    }
    Ok(())
}
