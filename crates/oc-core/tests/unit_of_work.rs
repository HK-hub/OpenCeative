//! UnitOfWork 集成测试：跨仓储原子提交、回滚、嵌套拒绝与事务结束后失效。

mod common;

use std::time::Duration;

use common::{setup_session, temp_root};
use oc_core::StoreError;
use oc_core::domain::models::{MessageDraft, RunSnapshot};
use oc_core::domain::repositories::with_unit_of_work;
use oc_protocol::{EventKind, MessageRole};
use serde_json::json;

#[tokio::test]
async fn unit_of_work_commits_cross_repository_writes_together() {
    let root = temp_root("oc-uow-commit");
    let (repositories, session_id) = setup_session(&root).await;
    let snapshot = RunSnapshot::new("run-uow", &session_id, "turn-uow", "awaiting_model", 1_000);

    with_unit_of_work(
        &*repositories.unit_of_work,
        async |tx| -> Result<(), StoreError> {
            tx.messages
                .append_message(MessageDraft::text(&session_id, MessageRole::User, "hello"))
                .await?;
            tx.events
                .append_event(&session_id, EventKind::TurnStarted, json!({}))
                .await?;
            tx.run_snapshots.save(snapshot.clone()).await?;
            Ok(())
        },
    )
    .await
    .expect("事务提交成功");

    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息");
    assert_eq!(messages.len(), 1);
    let events = repositories
        .events
        .list_events(&session_id, 0, 10)
        .await
        .expect("读取事件");
    assert_eq!(events.events.len(), 2);
    assert_eq!(events.events[1].kind, EventKind::TurnStarted);
    assert!(
        repositories
            .run_snapshots
            .load("run-uow")
            .await
            .expect("读取快照")
            .is_some()
    );
    let summary = repositories
        .session_summaries
        .get(&session_id)
        .await
        .expect("读取摘要")
        .expect("摘要存在");
    assert_eq!(summary.summary.turns_started, 1);
    assert_eq!(summary.summary.last_event_seq, 2);
}

#[tokio::test]
async fn unit_of_work_rolls_back_all_writes_on_error() {
    let root = temp_root("oc-uow-rollback");
    let (repositories, session_id) = setup_session(&root).await;

    let result: Result<(), StoreError> = with_unit_of_work(
        &*repositories.unit_of_work,
        async |tx| -> Result<(), StoreError> {
            tx.messages
                .append_message(MessageDraft::text(
                    &session_id,
                    MessageRole::User,
                    "rollback",
                ))
                .await?;
            tx.events
                .append_event(&session_id, EventKind::TurnStarted, json!({}))
                .await?;
            Err(StoreError::InvalidData("模拟失败".to_owned()))
        },
    )
    .await;
    assert!(matches!(result, Err(StoreError::InvalidData(_))));

    assert!(
        repositories
            .messages
            .list_messages(&session_id)
            .await
            .expect("读取消息")
            .is_empty()
    );
    let events = repositories
        .events
        .list_events(&session_id, 0, 10)
        .await
        .expect("读取事件");
    assert_eq!(events.events.len(), 1, "只保留会话创建事件");
    let summary = repositories
        .session_summaries
        .get(&session_id)
        .await
        .expect("读取摘要")
        .expect("摘要存在");
    assert_eq!(summary.summary.turns_started, 0);
    assert_eq!(summary.summary.last_event_seq, 1);
}

#[tokio::test]
async fn explicit_rollback_discards_writes_and_returns_receipt() {
    let root = temp_root("oc-uow-explicit");
    let (repositories, session_id) = setup_session(&root).await;
    let unit = repositories.unit_of_work.begin().await.expect("开启事务");
    unit.repositories()
        .messages
        .append_message(MessageDraft::text(
            &session_id,
            MessageRole::User,
            "discard",
        ))
        .await
        .expect("事务内写消息");
    unit.rollback().await.expect("回滚事务");
    assert!(
        repositories
            .messages
            .list_messages(&session_id)
            .await
            .expect("读取消息")
            .is_empty()
    );

    let committed = repositories
        .unit_of_work
        .begin()
        .await
        .expect("再次开启事务");
    committed
        .repositories()
        .events
        .append_event(&session_id, EventKind::TurnStarted, json!({}))
        .await
        .expect("事务内写事件");
    let receipt = committed.commit().await.expect("提交事务");
    assert!(receipt.committed_at_ms > 0);
    let events = repositories
        .events
        .list_events(&session_id, 0, 10)
        .await
        .expect("读取事件");
    assert_eq!(events.events.len(), 2);
}

#[tokio::test]
async fn nested_unit_of_work_is_rejected_without_blocking() {
    let root = temp_root("oc-uow-nested");
    let (repositories, _session_id) = setup_session(&root).await;
    let unit = repositories.unit_of_work.begin().await.expect("开启事务");
    let nested = tokio::time::timeout(
        Duration::from_secs(2),
        unit.repositories().unit_of_work.begin(),
    )
    .await
    .expect("嵌套 begin 不得阻塞");
    assert!(matches!(nested, Err(StoreError::NestedUnitOfWork)));
    unit.rollback().await.expect("回滚事务");
}

#[tokio::test]
async fn closed_unit_of_work_repositories_fail_and_pool_stays_usable() {
    let root = temp_root("oc-uow-closed");
    let (repositories, session_id) = setup_session(&root).await;
    let unit = repositories.unit_of_work.begin().await.expect("开启事务");
    let tx_repositories = unit.repositories().clone();
    unit.commit().await.expect("提交事务");

    let error = tx_repositories
        .events
        .append_event(&session_id, EventKind::TurnStarted, json!({}))
        .await
        .expect_err("已结束事务的仓储必须拒绝写入");
    assert!(matches!(error, StoreError::Database(_)));

    repositories
        .events
        .append_event(&session_id, EventKind::TurnStarted, json!({}))
        .await
        .expect("池仓储仍可写");
    let events = repositories
        .events
        .list_events(&session_id, 0, 10)
        .await
        .expect("读取事件");
    assert_eq!(events.events.len(), 2);
}
