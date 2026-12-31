//! 外层策略总线测试：单活许可、忙碌跳过与注入 turn 执行。

mod common;

use std::sync::Arc;

use common::harness_support::final_response;
use common::{setup_session, temp_root};
use oc_core::domain::models::MessageDraft;
use oc_core::harness::{
    AutoApprovalGateway, ChatProvider, Harness, HarnessSettings, MockProvider, WakeSource,
};
use oc_protocol::{ApprovalDecision, MessageRole, TurnResultStatus};

#[tokio::test]
async fn outer_policy_bus_grants_single_active_permit_and_runs_injected_turn() {
    let root = temp_root("oc-outer-policy-bus");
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
        .outer_policy
        .try_start(&session_id, WakeSource::Background)
        .await
        .expect("尝试获取许可")
        .expect("空闲会话应获得许可");
    let second = harness
        .outer_policy
        .try_start(&session_id, WakeSource::Team)
        .await
        .expect("尝试第二个许可")
        .is_none();
    assert!(second, "已有活动 turn 时第二个外层来源必须被跳过");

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
    harness.outer_policy.wait_idle(&session_id).await;
    let third = harness
        .outer_policy
        .try_start(&session_id, WakeSource::Inbox)
        .await
        .expect("空闲后可再次获取许可");
    assert!(third.is_some(), "turn 结束后许可必须释放");
    drop(third);
    assert_eq!(WakeSource::Cron.as_str(), "cron");
}
