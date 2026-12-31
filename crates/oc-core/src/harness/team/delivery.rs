//! lead 邮箱投递：空闲时注入 `<teammate-message>` 并运行 turn，忙碌时等待当前 turn 结束。

use std::sync::Arc;

use oc_protocol::MessageRole;
use tokio::sync::watch;

use crate::domain::models::MessageDraft;
use crate::harness::driver::{AgentLoopDeps, StateMachineAgentLoop, TurnGuard};
use crate::harness::error::HarnessError;
use crate::harness::hooks::{HookContext, HookScope, NotificationPayload};

use super::message;
use super::runtime::TeamRuntime;
use super::types::{MAX_TEAM_INBOX_BATCH, TeamMessage};

/// 单次 lead 投递推进结果。
enum DeliveryStep {
    /// 已处理一批消息，继续尝试下一批。
    Continue,
    /// lead 有活动 turn，等待其结束。
    WaitIdle,
    /// 无待处理消息或发生错误，结束本次投递任务。
    Stop,
}

/// 在后台投递 lead 待处理邮箱消息；发送方不等待 lead 的模型 turn。
pub(crate) fn spawn_lead_delivery(runtime: TeamRuntime, lead_session_id: String) {
    // 每个 lead 的投递任务由邮箱 claim 去重：多个任务并发时只有领取到消息的任务会执行 turn。
    drop(tokio::spawn(async move {
        deliver_lead_messages(runtime, lead_session_id).await;
    }));
}

async fn deliver_lead_messages(runtime: TeamRuntime, lead_session_id: String) {
    let loop_impl = Arc::new(StateMachineAgentLoop::with_runtime(
        AgentLoopDeps {
            repositories: runtime.repositories.clone(),
            provider: Arc::clone(&runtime.provider),
            tools: Arc::clone(&runtime.tools),
            policy: Arc::clone(&runtime.policy),
            approvals: Arc::clone(&runtime.approvals),
            settings: Arc::clone(&runtime.settings),
            hooks: Arc::clone(&runtime.hooks),
        },
        Arc::clone(&runtime.loop_runtime),
    ));
    loop {
        match deliver_next(&runtime, &lead_session_id, &loop_impl).await {
            DeliveryStep::Continue => {}
            DeliveryStep::WaitIdle => runtime.turns.wait_idle(&lead_session_id).await,
            DeliveryStep::Stop => return,
        }
    }
}

async fn deliver_next(
    runtime: &TeamRuntime,
    lead_session_id: &str,
    loop_impl: &Arc<StateMachineAgentLoop>,
) -> DeliveryStep {
    match runtime.turns.try_start(lead_session_id) {
        Ok((cancel_rx, guard)) => {
            deliver_claimed(runtime, lead_session_id, loop_impl, cancel_rx, guard).await
        }
        Err(HarnessError::ActiveTurnExists) => DeliveryStep::WaitIdle,
        Err(error) => {
            tracing::warn!(error = %error, "登记 lead 团队消息 turn 失败");
            DeliveryStep::Stop
        }
    }
}

async fn deliver_claimed(
    runtime: &TeamRuntime,
    lead_session_id: &str,
    loop_impl: &Arc<StateMachineAgentLoop>,
    cancel_rx: watch::Receiver<bool>,
    guard: TurnGuard,
) -> DeliveryStep {
    let Some(messages) = claim_lead_messages(runtime, lead_session_id).await else {
        drop(guard);
        return DeliveryStep::Stop;
    };
    if !append_lead_prompt(runtime, lead_session_id, &messages).await {
        drop(guard);
        return DeliveryStep::Stop;
    }
    if let Err(error) = loop_impl
        .run_injected_turn(lead_session_id, cancel_rx)
        .await
    {
        tracing::warn!(error = %error, "lead 处理团队消息的 turn 失败");
    }
    drop(guard);
    DeliveryStep::Continue
}

async fn claim_lead_messages(
    runtime: &TeamRuntime,
    lead_session_id: &str,
) -> Option<Vec<TeamMessage>> {
    match runtime
        .repositories
        .team
        .claim_pending_messages(
            lead_session_id,
            MAX_TEAM_INBOX_BATCH,
            runtime.clock.now_ms(),
        )
        .await
    {
        Ok(messages) if messages.is_empty() => None,
        Ok(messages) => Some(messages),
        Err(error) => {
            tracing::warn!(error = %error, "读取 lead 团队邮箱失败");
            None
        }
    }
}

async fn append_lead_prompt(
    runtime: &TeamRuntime,
    lead_session_id: &str,
    messages: &[TeamMessage],
) -> bool {
    let prompt = message::format_inbox_prompt(messages);
    let cwd = runtime
        .repositories
        .sessions
        .get_session(lead_session_id)
        .await
        .ok()
        .flatten()
        .map(|session| session.cwd)
        .unwrap_or_default();
    let payload = NotificationPayload::new(
        "team_message",
        prompt.clone(),
        Some(lead_session_id.to_owned()),
    );
    let _ = runtime
        .hooks
        .evaluate_async(&HookContext::notification(
            HookScope::new(lead_session_id, "", "", cwd),
            payload,
        ))
        .await;
    match runtime
        .repositories
        .messages
        .append_message(MessageDraft::text(
            lead_session_id.to_owned(),
            MessageRole::User,
            prompt,
        ))
        .await
    {
        Ok(_) => true,
        Err(error) => {
            tracing::warn!(error = %error, "写入 lead 团队消息失败");
            false
        }
    }
}
