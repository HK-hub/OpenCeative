//! 上下文溢出自动压缩恢复契约测试：单次恢复、失败边界、预算与事件。

mod common;

use std::sync::Arc;

use common::overflow_support::{
    claim_epoch, last_turn_failure_reason, recovery_settings, response_with_usage,
    scripted_recovery_provider, seed_old_history, service_with_provider, start_turn_rpc,
};
use common::{setup_session, temp_root};
use oc_core::domain::models::ModelCallKind;
use oc_core::harness::{ChatProvider, MockProvider, ProviderError};
use oc_protocol::{EventKind, JsonRpcErrorCode, TurnResultStatus, TurnStartResult};

#[tokio::test]
async fn context_overflow_compacts_once_retries_and_records_cost_and_triggers() {
    let root = temp_root("opencreative-overflow-recovery");
    let (repositories, session_id) = setup_session(&root).await;
    let lease_epoch = claim_epoch(&repositories, &session_id).await;
    seed_old_history(&repositories, &session_id).await;
    let provider = scripted_recovery_provider();
    let service = service_with_provider(
        repositories.clone(),
        provider.clone() as Arc<dyn ChatProvider>,
        recovery_settings(true),
    );

    let rpc = start_turn_rpc(&service, &session_id, lease_epoch, "继续").await;
    let result: TurnStartResult =
        serde_json::from_value(rpc.result.expect("溢出恢复后 turn 应成功"))
            .expect("解析 turn 结果");
    assert_eq!(result.status, TurnResultStatus::Completed);
    assert_eq!(result.final_response, "恢复完成");

    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 3, "应依次为溢出请求、摘要请求、重试请求");
    assert!(requests[0].messages.iter().any(|message| {
        message
            .content
            .as_deref()
            .is_some_and(|content| content.contains("旧问题"))
    }));
    assert!(requests[1].tools.is_empty(), "摘要请求不携带工具声明");
    assert!(requests[2].messages.iter().any(|message| {
        message
            .content
            .as_deref()
            .is_some_and(|content| content.contains("历史摘要"))
    }));
    assert!(
        requests[2]
            .messages
            .iter()
            .any(|message| message.content.as_deref() == Some("保留问题"))
    );
    assert!(!requests[2].messages.iter().any(|message| {
        message
            .content
            .as_deref()
            .is_some_and(|content| content.contains("旧问题"))
    }));

    let compaction = repositories
        .compactions
        .latest_compaction(&session_id)
        .await
        .expect("读取压缩记录")
        .expect("应写入压缩记录");
    assert_eq!(compaction.summary, "历史摘要");
    assert_eq!(
        compaction.system_snapshot.expect("压缩快照")["trigger"],
        "overflow_recovery"
    );
    let events = repositories
        .events
        .list_events(&session_id, 0, 100)
        .await
        .expect("读取事件");
    let compacted_event = events
        .events
        .iter()
        .find(|event| event.kind == EventKind::ContextCompacted)
        .expect("应写入 ContextCompacted 事件");
    assert_eq!(compacted_event.payload["trigger"], "overflow_recovery");

    let ledger = repositories
        .model_calls
        .list_by_session(&session_id)
        .await
        .expect("读取账单");
    assert_eq!(ledger.len(), 2);
    assert_eq!(ledger[0].kind, ModelCallKind::Compaction);
    assert_eq!(ledger[1].kind, ModelCallKind::Conversation);
    let expected_cost: u64 = ledger.iter().map(|record| record.total_cost_micros).sum();
    let snapshot = repositories
        .run_snapshots
        .load(&result.run_id)
        .await
        .expect("读取快照")
        .expect("快照存在");
    assert!(snapshot.completed);
    assert_eq!(snapshot.total_tokens, 650);
    assert_eq!(snapshot.output_tokens, 150);
    assert_eq!(snapshot.cost_micros, expected_cost);
}

#[tokio::test]
async fn second_context_overflow_is_terminal_without_second_compaction() {
    let root = temp_root("opencreative-overflow-twice");
    let (repositories, session_id) = setup_session(&root).await;
    let lease_epoch = claim_epoch(&repositories, &session_id).await;
    seed_old_history(&repositories, &session_id).await;
    let provider = Arc::new(MockProvider::default());
    provider.push_error(ProviderError::ContextOverflow("first".to_owned()));
    provider.push_response(response_with_usage("历史摘要", 10, 5));
    provider.push_error(ProviderError::ContextOverflow("second".to_owned()));
    let service = service_with_provider(
        repositories.clone(),
        provider.clone() as Arc<dyn ChatProvider>,
        recovery_settings(true),
    );

    let rpc = start_turn_rpc(&service, &session_id, lease_epoch, "继续").await;
    assert_eq!(
        rpc.error.expect("二次溢出应失败").code,
        JsonRpcErrorCode::PROVIDER_ERROR
    );
    assert_eq!(provider.recorded_requests().len(), 3);
    assert!(
        repositories
            .compactions
            .latest_compaction(&session_id)
            .await
            .expect("读取压缩记录")
            .is_some(),
        "第一次溢出仍应保留压缩记录"
    );
    assert_eq!(
        last_turn_failure_reason(&repositories, &session_id)
            .await
            .as_deref(),
        Some("provider_context_overflow")
    );
}

#[tokio::test]
async fn disabled_auto_compact_skips_overflow_recovery() {
    let root = temp_root("opencreative-overflow-disabled");
    let (repositories, session_id) = setup_session(&root).await;
    let lease_epoch = claim_epoch(&repositories, &session_id).await;
    seed_old_history(&repositories, &session_id).await;
    let provider = Arc::new(MockProvider::default());
    provider.push_error(ProviderError::ContextOverflow("overflow".to_owned()));
    let service = service_with_provider(
        repositories.clone(),
        provider.clone() as Arc<dyn ChatProvider>,
        recovery_settings(false),
    );

    let rpc = start_turn_rpc(&service, &session_id, lease_epoch, "继续").await;
    assert_eq!(
        rpc.error.expect("关闭自动压缩应直接失败").code,
        JsonRpcErrorCode::PROVIDER_ERROR
    );
    assert_eq!(provider.recorded_requests().len(), 1);
    assert!(
        repositories
            .compactions
            .latest_compaction(&session_id)
            .await
            .expect("读取压缩记录")
            .is_none()
    );
    assert_eq!(
        last_turn_failure_reason(&repositories, &session_id)
            .await
            .as_deref(),
        Some("provider_context_overflow")
    );
}

#[tokio::test]
async fn failed_summary_is_terminal_and_writes_no_compaction() {
    let root = temp_root("opencreative-overflow-summary-fail");
    let (repositories, session_id) = setup_session(&root).await;
    let lease_epoch = claim_epoch(&repositories, &session_id).await;
    seed_old_history(&repositories, &session_id).await;
    let provider = Arc::new(MockProvider::default());
    provider.push_error(ProviderError::ContextOverflow("overflow".to_owned()));
    provider.push_error(ProviderError::Protocol("摘要失败".to_owned()));
    let service = service_with_provider(
        repositories.clone(),
        provider.clone() as Arc<dyn ChatProvider>,
        recovery_settings(true),
    );

    let rpc = start_turn_rpc(&service, &session_id, lease_epoch, "继续").await;
    assert_eq!(
        rpc.error.expect("摘要失败应失败").code,
        JsonRpcErrorCode::TURN_FAILED
    );
    assert_eq!(provider.recorded_requests().len(), 2);
    assert!(
        repositories
            .compactions
            .latest_compaction(&session_id)
            .await
            .expect("读取压缩记录")
            .is_none()
    );
    assert_eq!(
        last_turn_failure_reason(&repositories, &session_id)
            .await
            .as_deref(),
        Some("compaction_error")
    );
}

#[tokio::test]
async fn no_compaction_progress_preserves_original_overflow_error() {
    let root = temp_root("opencreative-overflow-no-progress");
    let (repositories, session_id) = setup_session(&root).await;
    let lease_epoch = claim_epoch(&repositories, &session_id).await;
    let provider = Arc::new(MockProvider::default());
    provider.push_error(ProviderError::ContextOverflow("overflow".to_owned()));
    let service = service_with_provider(
        repositories.clone(),
        provider.clone() as Arc<dyn ChatProvider>,
        recovery_settings(true),
    );

    let rpc = start_turn_rpc(&service, &session_id, lease_epoch, "只有一条消息").await;
    assert_eq!(
        rpc.error.expect("无进展应保留原始溢出错误").code,
        JsonRpcErrorCode::PROVIDER_ERROR
    );
    assert_eq!(provider.recorded_requests().len(), 1);
    assert!(
        repositories
            .compactions
            .latest_compaction(&session_id)
            .await
            .expect("读取压缩记录")
            .is_none()
    );
    assert_eq!(
        last_turn_failure_reason(&repositories, &session_id)
            .await
            .as_deref(),
        Some("provider_context_overflow")
    );
}
