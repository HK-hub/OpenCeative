//! lead 邮箱投递：通过外层策略总线获取会话许可、注入 `<teammate-message>` 并运行 turn。

use oc_protocol::MessageRole;

use crate::domain::models::MessageDraft;
use crate::harness::driver::WakeSource;
use crate::harness::hooks::{HookContext, HookScope, NotificationPayload};

use super::message;
use super::runtime::TeamRuntime;
use super::types::{MAX_TEAM_INBOX_BATCH, TeamMessage};

/// 在后台投递 lead 待处理邮箱消息；发送方不等待 lead 的模型 turn。
pub(crate) fn spawn_lead_delivery(runtime: TeamRuntime, lead_session_id: String) {
    // 每个 lead 的投递任务由邮箱 claim 去重：多个任务并发时只有领取到消息的任务会执行 turn。
    drop(tokio::spawn(async move {
        deliver_lead_messages(runtime, lead_session_id).await;
    }));
}

async fn deliver_lead_messages(runtime: TeamRuntime, lead_session_id: String) {
    loop {
        let permit = match runtime
            .outer_policy
            .try_start(&lead_session_id, WakeSource::Team)
            .await
        {
            Ok(Some(permit)) => permit,
            Ok(None) => {
                runtime.outer_policy.wait_idle(&lead_session_id).await;
                continue;
            }
            Err(error) => {
                tracing::warn!(error = %error, "登记 lead 团队消息 turn 失败");
                return;
            }
        };
        let Some(messages) = claim_lead_messages(&runtime, &lead_session_id).await else {
            drop(permit);
            return;
        };
        if !append_lead_prompt(&runtime, &lead_session_id, &messages).await {
            drop(permit);
            return;
        }
        if let Err(error) = permit.run_injected().await {
            tracing::warn!(error = %error, "lead 处理团队消息的 turn 失败");
        }
    }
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
    let session = runtime
        .repositories
        .sessions
        .get_session(lead_session_id)
        .await
        .ok()
        .flatten();
    let cwd = session
        .as_ref()
        .map(|session| session.cwd.clone())
        .unwrap_or_default();
    let model = runtime.settings.snapshot().default_model.clone();
    let scope = match &session {
        Some(session) => HookScope::for_session(
            session,
            runtime.outer_policy.provider().as_ref(),
            "",
            "",
            std::path::Path::new(&cwd),
            Some(&model),
        ),
        None => HookScope::new(lead_session_id, "", "", cwd),
    };
    let payload = NotificationPayload::new(
        "team_message",
        prompt.clone(),
        Some(lead_session_id.to_owned()),
    );
    let _ = runtime
        .outer_policy
        .hooks()
        .evaluate_async(&HookContext::notification(scope, payload))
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
