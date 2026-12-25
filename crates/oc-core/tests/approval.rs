//! 审批代理测试：会话绑定、controller epoch、取消与过期。

use std::sync::Arc;

use oc_core::harness::approval::{ApprovalBroker, ApprovalError, ApprovalGateway, ApprovalPrompt};
use oc_core::harness::clock::ManualClock;
use oc_protocol::{ApprovalDecision, ApprovalRisk};

fn prompt(id: &str) -> ApprovalPrompt {
    ApprovalPrompt {
        id: id.to_owned(),
        session_id: "session-1".to_owned(),
        run_id: "run-1".to_owned(),
        tool_call_id: "call-1".to_owned(),
        tool_name: "write_file".to_owned(),
        risk: ApprovalRisk::Medium,
        summary: "写入文件".to_owned(),
        call_index: 0,
        arguments_digest: "digest".to_owned(),
        controller_epoch: None,
        expires_at_ms: None,
    }
}

#[tokio::test]
async fn broker_resolves_matching_session_only() {
    let broker = Arc::new(ApprovalBroker::new());
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let waiter = {
        let broker = Arc::clone(&broker);
        tokio::spawn(async move {
            broker
                .request_approval(prompt("approval-1"), cancel_rx)
                .await
        })
    };
    while broker.pending_count() == 0 {
        tokio::task::yield_now().await;
    }
    assert!(!broker.resolve("other-session", "approval-1", 1, ApprovalDecision::Allow));
    assert!(broker.resolve("session-1", "approval-1", 1, ApprovalDecision::Allow));
    assert_eq!(
        waiter.await.expect("审批任务可 join").expect("审批决定"),
        ApprovalDecision::Allow
    );
    assert_eq!(broker.pending_count(), 0);
}

#[tokio::test]
async fn broker_removes_pending_request_when_cancelled() {
    let broker = Arc::new(ApprovalBroker::new());
    let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let waiter = {
        let broker = Arc::clone(&broker);
        tokio::spawn(async move {
            broker
                .request_approval(prompt("approval-2"), cancel_rx)
                .await
        })
    };
    while broker.pending_count() == 0 {
        tokio::task::yield_now().await;
    }
    cancel_tx.send(true).expect("发送取消信号");
    assert!(waiter.await.expect("审批任务可 join").is_err());
    assert_eq!(broker.pending_count(), 0);
}

#[tokio::test]
async fn broker_binds_controller_epoch_and_expires() {
    let clock = Arc::new(ManualClock::new(1_000));
    let broker = Arc::new(ApprovalBroker::with_clock(clock.clone()));
    let mut bound = prompt("approval-3");
    bound.controller_epoch = Some(7);
    bound.expires_at_ms = Some(2_000);
    let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let waiter = {
        let broker = Arc::clone(&broker);
        tokio::spawn(async move { broker.request_approval(bound, cancel_rx).await })
    };
    while broker.pending_count() == 0 {
        tokio::task::yield_now().await;
    }
    assert!(!broker.can_resolve("session-1", "approval-3", 6));
    assert!(!broker.resolve("session-1", "approval-3", 6, ApprovalDecision::Allow));
    assert!(broker.can_resolve("session-1", "approval-3", 7));
    clock.advance_ms(1_000);
    assert!(!broker.can_resolve("session-1", "approval-3", 7));
    _ = cancel_tx.send(true);
    assert!(waiter.await.expect("任务可 join").is_err());

    let mut expiring = prompt("approval-4");
    expiring.expires_at_ms = Some(1_000);
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let result = broker.request_approval(expiring, cancel_rx).await;
    assert!(matches!(result, Err(ApprovalError::Expired)));
}
