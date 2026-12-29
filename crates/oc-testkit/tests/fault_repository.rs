//! UnitOfWork 故障注入集成测试：提交失败回滚、无脏状态与后续重试成功。

mod support;

use std::sync::Arc;

use oc_core::domain::error::StoreError;
use oc_core::domain::models::MessageDraft;
use oc_core::domain::repositories::with_unit_of_work;
use oc_core::harness::{HarnessError, MockProvider};
use oc_protocol::{EventKind, MessageRole, TurnResultStatus};
use oc_testkit::{
    TestDir, Trigger, assert_contiguous_event_seq, count_events, with_injected_unit_of_work_fault,
};

const FAILURE_MESSAGE: &str = "注入的提交失败";
const PROMPT: &str = "请回答";

#[tokio::test]
async fn unit_of_work_commit_failure_rolls_back_all_writes() {
    let dir = TestDir::new("fault-uow-commit").expect("创建测试目录");
    let (repos, session) = support::session(dir.path()).await;
    let (patched, factory) =
        with_injected_unit_of_work_fault(&repos, Trigger::Once(1), FAILURE_MESSAGE);
    assert_eq!(support::events(&repos, &session).await.len(), 1);

    let result: Result<(), StoreError> = with_unit_of_work(
        &*patched.unit_of_work,
        async |tx| -> Result<(), StoreError> {
            tx.messages
                .append_message(MessageDraft::text(
                    session.clone(),
                    MessageRole::User,
                    "不应落库",
                ))
                .await?;
            tx.events
                .append_event(&session, EventKind::TurnStarted, serde_json::json!({}))
                .await?;
            Ok(())
        },
    )
    .await;
    assert!(
        matches!(&result, Err(StoreError::Unavailable(message)) if message == FAILURE_MESSAGE),
        "实际结果：{result:?}"
    );
    assert!(
        support::messages(&repos, &session).await.is_empty(),
        "消息必须回滚"
    );
    assert_eq!(
        support::events(&repos, &session).await.len(),
        1,
        "事件必须回滚，仅保留 SessionCreated"
    );
    assert_eq!(factory.injector().calls(), 1);
    assert_eq!(factory.injector().injections(), 1);

    with_unit_of_work(
        &*patched.unit_of_work,
        async |tx| -> Result<(), StoreError> {
            tx.messages
                .append_message(MessageDraft::text(
                    session.clone(),
                    MessageRole::User,
                    "已落库",
                ))
                .await?;
            tx.events
                .append_event(&session, EventKind::TurnStarted, serde_json::json!({}))
                .await?;
            Ok(())
        },
    )
    .await
    .expect("故障耗尽后应提交成功");
    assert_eq!(support::messages(&repos, &session).await.len(), 1);
    let events = support::events(&repos, &session).await;
    assert_eq!(events.len(), 2);
    assert_contiguous_event_seq(&events);
}

#[tokio::test]
async fn turn_start_commit_failure_leaves_no_partial_state_and_retry_succeeds() {
    let dir = TestDir::new("fault-uow-turn").expect("创建测试目录");
    let (repos, session) = support::session(dir.path()).await;
    let (patched, factory) =
        with_injected_unit_of_work_fault(&repos, Trigger::Once(1), FAILURE_MESSAGE);
    let provider = Arc::new(MockProvider::new(vec![support::final_response("重试成功")]));
    let driver = support::build_code_loop(&patched, provider, support::settings());

    let (_tx, cancel) = tokio::sync::watch::channel(false);
    let error = driver
        .run_turn(&session, PROMPT.to_owned(), cancel)
        .await
        .expect_err("首次 turn 启动提交应失败");
    assert!(
        matches!(&error, HarnessError::Store(StoreError::Unavailable(_))),
        "实际错误：{error}"
    );
    assert_eq!(factory.injector().injections(), 1);
    assert!(
        support::messages(&repos, &session).await.is_empty(),
        "用户消息不得残留"
    );
    let events = support::events(&repos, &session).await;
    assert_eq!(
        count_events(&events, EventKind::TurnStarted),
        0,
        "TurnStarted 必须随事务回滚"
    );
    assert_eq!(count_events(&events, EventKind::TurnFailed), 1);
    assert_contiguous_event_seq(&events);

    let (_tx, cancel) = tokio::sync::watch::channel(false);
    let result = driver
        .run_turn(&session, PROMPT.to_owned(), cancel)
        .await
        .expect("故障耗尽后重试应完成");
    assert_eq!(result.status, TurnResultStatus::Completed);
    assert_eq!(result.final_response, "重试成功");
    let messages = support::messages(&repos, &session).await;
    assert_eq!(support::count_role(&messages, MessageRole::User), 1);
    assert_eq!(support::count_role(&messages, MessageRole::Assistant), 1);
    let events = support::events(&repos, &session).await;
    assert_contiguous_event_seq(&events);
    assert_eq!(count_events(&events, EventKind::TurnCompleted), 1);
}
