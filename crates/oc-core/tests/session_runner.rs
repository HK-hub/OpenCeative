//! 统一 SessionRunner 测试：单活许可、doorbell 唤醒与重启恢复。

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::harness_support::final_response;
use common::{TEST_AUTH_TOKEN, setup_session, temp_root};
use oc_core::domain::models::MessageDraft;
use oc_core::domain::repositories::{WakeSource, with_unit_of_work};
use oc_core::harness::{AutoApprovalGateway, ChatProvider, Harness, HarnessSettings, MockProvider};
use oc_core::{CoreService, Repositories, SqliteDatabase};
use oc_protocol::{ApprovalDecision, MessageRole, TurnResultStatus};

const WAIT_TIMEOUT_MS: u64 = 5_000;

async fn wait_until<F, Fut>(condition: F, label: &str)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    let mut condition = condition;
    let deadline = tokio::time::Instant::now() + Duration::from_millis(WAIT_TIMEOUT_MS);
    loop {
        if condition().await {
            return;
        }
        assert!(tokio::time::Instant::now() < deadline, "等待超时：{label}");
        tokio::task::yield_now().await;
    }
}

async fn mark_injected_wake(
    repositories: &Repositories,
    session_id: &str,
    content: &str,
    source: WakeSource,
) {
    mark_injected_wakes(repositories, session_id, content, &[source]).await;
}

async fn mark_injected_wakes(
    repositories: &Repositories,
    session_id: &str,
    content: &str,
    sources: &[WakeSource],
) {
    let now_ms = 1_000;
    with_unit_of_work(
        &*repositories.unit_of_work,
        async |repos| -> Result<(), oc_core::StoreError> {
            repos
                .messages
                .append_message(MessageDraft::text(
                    session_id,
                    MessageRole::User,
                    content.to_owned(),
                ))
                .await?;
            for source in sources {
                repos
                    .session_runner
                    .mark_wake(session_id, *source, now_ms)
                    .await?;
            }
            Ok(())
        },
    )
    .await
    .expect("写入注入消息与 doorbell");
}

#[tokio::test]
async fn session_runner_grants_single_active_permit_and_runs_injected_turn() {
    let root = temp_root("oc-session-runner-permit");
    let (repositories, session_id) = setup_session(&root).await;
    let provider: Arc<dyn ChatProvider> =
        Arc::new(MockProvider::new(vec![final_response("处理完成")]));
    let harness = Harness::new(
        &repositories,
        provider,
        HarnessSettings::default(),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    let first = harness
        .session_runner
        .try_start(&session_id, WakeSource::Background)
        .expect("尝试获取许可")
        .expect("空闲会话应获得许可");
    let second = harness
        .session_runner
        .try_start(&session_id, WakeSource::Team)
        .expect("尝试第二个许可")
        .is_none();
    assert!(second, "已有活动 turn 时第二个来源必须被跳过");

    repositories
        .messages
        .append_message(MessageDraft::text(
            &session_id,
            MessageRole::User,
            "[harness] 注入通知",
        ))
        .await
        .expect("写入注入消息");
    let result = first.run_injected().await.expect("注入 turn 应完成");
    assert_eq!(result.status, TurnResultStatus::Completed);
    assert_eq!(result.final_response, "处理完成");
    harness.session_runner.wait_idle(&session_id).await;
    let third = harness
        .session_runner
        .try_start(&session_id, WakeSource::Inbox)
        .expect("空闲后可再次获取许可");
    assert!(third.is_some(), "turn 结束后许可必须释放");
    drop(third);
    assert_eq!(WakeSource::Cron.as_str(), "cron");
}

#[tokio::test]
async fn request_wake_reads_persisted_doorbell_and_runs_injected_turn() {
    let root = temp_root("oc-session-runner-wake");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![final_response("已处理注入")]));
    let harness = Harness::new(
        &repositories,
        Arc::clone(&provider) as Arc<dyn ChatProvider>,
        HarnessSettings::default(),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    mark_injected_wake(
        &repositories,
        &session_id,
        "[harness] 后台任务结果",
        WakeSource::Background,
    )
    .await;
    harness
        .session_runner
        .request_wake(&session_id, WakeSource::Background);
    wait_until(
        || async { provider.recorded_requests().len() == 1 },
        "runner 应处理 doorbell",
    )
    .await;
    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息");
    assert!(
        messages
            .iter()
            .any(|message| message.role == MessageRole::Assistant
                && message.content.contains("已处理注入")),
        "注入 turn 应写入助手答复"
    );
}

#[tokio::test]
async fn multiple_doorbell_sources_coalesce_into_one_injected_turn() {
    let root = temp_root("oc-session-runner-coalesce");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![final_response("合并处理")]));
    let harness = Harness::new(
        &repositories,
        Arc::clone(&provider) as Arc<dyn ChatProvider>,
        HarnessSettings::default(),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    mark_injected_wakes(
        &repositories,
        &session_id,
        "[harness] 多来源通知",
        &[WakeSource::Background, WakeSource::Subagent],
    )
    .await;
    harness
        .session_runner
        .request_wake(&session_id, WakeSource::Background);
    wait_until(
        || async { provider.recorded_requests().len() == 1 },
        "多来源应合并为一次 turn",
    )
    .await;
    wait_until(
        || async {
            repositories
                .session_runner
                .list_wakes(&session_id)
                .await
                .map(|wakes| wakes.is_empty())
                .unwrap_or(false)
        },
        "doorbell 应在 drain 后清空",
    )
    .await;
    assert_eq!(provider.recorded_requests().len(), 1);
}

#[tokio::test]
async fn busy_session_clears_non_waiting_wake_without_extra_turn() {
    let root = temp_root("oc-session-runner-busy");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![final_response("不应被调用")]));
    let harness = Harness::new(
        &repositories,
        Arc::clone(&provider) as Arc<dyn ChatProvider>,
        HarnessSettings::default(),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    let permit = harness
        .session_runner
        .try_start(&session_id, WakeSource::QuestionResume)
        .expect("占用会话")
        .expect("空闲会话可获得许可");
    mark_injected_wake(
        &repositories,
        &session_id,
        "[harness] 忙碌注入",
        WakeSource::Background,
    )
    .await;
    harness
        .session_runner
        .request_wake(&session_id, WakeSource::Background);
    wait_until(
        || async {
            repositories
                .session_runner
                .list_wakes(&session_id)
                .await
                .map(|wakes| wakes.is_empty())
                .unwrap_or(false)
        },
        "忙碌时非等待来源应清空 doorbell",
    )
    .await;
    drop(permit);
    harness.session_runner.wait_idle(&session_id).await;
    assert!(
        provider.recorded_requests().is_empty(),
        "忙碌注入不得在空闲后补跑额外 turn"
    );
}

#[tokio::test]
async fn persisted_doorbell_is_recovered_after_restart() {
    let root = temp_root("oc-session-runner-recover");
    let (repositories, session_id) = setup_session(&root).await;
    mark_injected_wake(
        &repositories,
        &session_id,
        "[harness] 重启前注入",
        WakeSource::Background,
    )
    .await;
    drop(repositories);

    let database = SqliteDatabase::open(root.join("core.db"))
        .await
        .expect("重新打开数据库");
    let reopened = database.repositories();
    let provider = Arc::new(MockProvider::new(vec![final_response("重启后完成")]));
    let service = CoreService::with_provider(
        reopened.clone(),
        TEST_AUTH_TOKEN,
        "test",
        Arc::clone(&provider) as Arc<dyn ChatProvider>,
    )
    .expect("重建 CoreService");
    let report = service
        .recover_pending_wakes()
        .await
        .expect("恢复持久 doorbell");
    assert_eq!(report.sessions, vec![session_id.clone()]);
    wait_until(
        || async { provider.recorded_requests().len() == 1 },
        "重启恢复应触发注入 turn",
    )
    .await;
    let messages = reopened
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取恢复后的消息");
    assert!(
        messages
            .iter()
            .any(|message| message.content.contains("重启后完成")),
        "恢复 turn 应完成并落库"
    );
}
