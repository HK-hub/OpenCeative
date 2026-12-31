//! lead 邮箱投递：原子领取邮箱、注入 `<teammate-message>`、写入 doorbell 并唤醒 runner。

use oc_protocol::MessageRole;

use crate::domain::models::MessageDraft;
use crate::domain::repositories::{WakeSource, with_unit_of_work};
use crate::harness::error::HarnessError;
use crate::harness::hooks::{HookContext, HookScope, NotificationPayload};

use super::message;
use super::runtime::TeamRuntime;
use super::types::MAX_TEAM_INBOX_BATCH;

/// 在后台领取并投递 lead 待处理邮箱消息；发送方不等待 lead 的模型 turn。
pub(crate) fn spawn_lead_delivery(runtime: TeamRuntime, lead_session_id: String) {
    // 邮箱 claim 原子去重：并发投递任务只会各自领取到不同批次。
    drop(tokio::spawn(async move {
        deliver_lead_messages(runtime, lead_session_id).await;
    }));
}

async fn deliver_lead_messages(runtime: TeamRuntime, lead_session_id: String) {
    loop {
        runtime.session_runner.wait_idle(&lead_session_id).await;
        match deliver_batch(&runtime, &lead_session_id).await {
            Ok(Some(prompt)) => {
                emit_notification(&runtime, &lead_session_id, prompt).await;
                runtime
                    .session_runner
                    .request_wake(&lead_session_id, WakeSource::Team);
            }
            Ok(None) => return,
            Err(error) => {
                tracing::warn!(error = %error, "lead 团队消息投递失败");
                return;
            }
        }
    }
}

async fn deliver_batch(
    runtime: &TeamRuntime,
    lead_session_id: &str,
) -> Result<Option<String>, HarnessError> {
    let now_ms = runtime.clock.now_ms();
    let session_id = lead_session_id.to_owned();
    with_unit_of_work(
        &*runtime.repositories.unit_of_work,
        async |repos| -> Result<Option<String>, HarnessError> {
            let messages = repos
                .team
                .claim_pending_messages(&session_id, MAX_TEAM_INBOX_BATCH, now_ms)
                .await?;
            if messages.is_empty() {
                return Ok(None);
            }
            let prompt = message::format_inbox_prompt(&messages);
            repos
                .messages
                .append_message(MessageDraft::text(
                    session_id.clone(),
                    MessageRole::User,
                    prompt.clone(),
                ))
                .await?;
            repos
                .session_runner
                .mark_wake(&session_id, WakeSource::Team, now_ms)
                .await?;
            Ok(Some(prompt))
        },
    )
    .await
}

async fn emit_notification(runtime: &TeamRuntime, lead_session_id: &str, prompt: String) {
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
            runtime.session_runner.provider().as_ref(),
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
        .session_runner
        .hooks()
        .evaluate_async(&HookContext::notification(scope, payload))
        .await;
}
