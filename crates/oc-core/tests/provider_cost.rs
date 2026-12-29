//! 成本治理集成测试：模型调用与压缩摘要的账本累计与来源标注。

mod common;

use std::sync::Arc;

use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::CoreService;
use oc_core::domain::models::{CostQuery, MessageDraft};
use oc_core::harness::{ChatProvider, ChatResponse, HarnessSettings, MockProvider, TokenUsage};
use oc_protocol::{
    MessageRole, RequestId, RpcRequest, SessionCompactParams, SessionCompactResult,
    TurnResultStatus, TurnStartParams, TurnStartResult, methods,
};

fn response_with_usage(content: &str, input_tokens: u64, output_tokens: u64) -> ChatResponse {
    ChatResponse {
        content: Some(content.to_owned()),
        reasoning: Vec::new(),
        tool_calls: Vec::new(),
        usage: TokenUsage {
            input_tokens,
            output_tokens,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
        },
        structured_output: None,
        finish_reason: None,
    }
}

async fn start_turn(
    service: &CoreService,
    session_id: &str,
    lease_epoch: u64,
    prompt: &str,
) -> TurnStartResult {
    let mut state = initialized_state(service).await;
    let response = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(1),
                methods::TURN_START,
                &TurnStartParams {
                    attachments: Vec::new(),
                    session_id: session_id.to_owned(),
                    client_id: "client-a".to_owned(),
                    lease_epoch,
                    prompt: prompt.to_owned(),
                },
            )
            .expect("构造 turn.start"),
        )
        .await;
    serde_json::from_value(response.result.expect("turn.start 成功")).expect("解析 turn 结果")
}

#[tokio::test]
async fn driver_records_catalog_cost_for_model_calls() {
    let root = temp_root("opencreative-provider-cost");
    let (repositories, session_id) = setup_session(&root).await;
    let claim = repositories
        .controllers
        .claim_controller(&session_id, "client-a")
        .await
        .expect("申请 controller");
    let lease_epoch = claim.controller.expect("controller 租约").lease_epoch;

    let provider = Arc::new(MockProvider::new(vec![response_with_usage(
        "完成", 1_000, 500,
    )]));
    let service = CoreService::with_provider(
        repositories,
        TEST_AUTH_TOKEN,
        "0.1.0",
        provider as Arc<dyn ChatProvider>,
    )
    .expect("创建 CoreService");
    let result = start_turn(&service, &session_id, lease_epoch, "你好").await;
    assert_eq!(result.status, TurnResultStatus::Completed);

    let summary = service
        .cost_summary(CostQuery::default())
        .await
        .expect("查询账单汇总");
    assert_eq!(summary.requests, 1);
    assert_eq!(summary.input_tokens, 1_000);
    assert_eq!(summary.output_tokens, 500);
    assert_eq!(summary.total_cost_micros, 450);
    assert_eq!(summary.catalog_priced_requests, 1);
    assert_eq!(summary.unknown_pricing_requests, 0);
    let model = &summary.by_model["gpt-4o-mini"];
    assert_eq!(model.requests, 1);
    assert_eq!(model.total_cost_micros, 450);
}

#[tokio::test]
async fn unknown_model_usage_is_marked_without_fake_cost() {
    let root = temp_root("opencreative-provider-cost-unknown");
    let (repositories, session_id) = setup_session(&root).await;
    let claim = repositories
        .controllers
        .claim_controller(&session_id, "client-a")
        .await
        .expect("申请 controller");
    let lease_epoch = claim.controller.expect("controller 租约").lease_epoch;

    let provider = Arc::new(MockProvider::new(vec![response_with_usage(
        "完成", 100, 100,
    )]));
    let settings = HarnessSettings {
        default_model: "unknown-model".to_owned(),
        ..HarnessSettings::default()
    };
    let service = CoreService::with_provider_and_settings(
        repositories,
        TEST_AUTH_TOKEN,
        "0.1.0",
        provider as Arc<dyn ChatProvider>,
        settings,
    )
    .expect("创建 CoreService");
    let result = start_turn(&service, &session_id, lease_epoch, "你好").await;
    assert_eq!(result.status, TurnResultStatus::Completed);

    let summary = service
        .cost_summary(CostQuery::default())
        .await
        .expect("查询账单汇总");
    assert_eq!(summary.requests, 1);
    assert_eq!(summary.total_cost_micros, 0);
    assert_eq!(summary.catalog_priced_requests, 0);
    assert_eq!(summary.unknown_pricing_requests, 1);
    assert!(summary.by_model.contains_key("unknown-model"));
}

#[tokio::test]
async fn manual_compaction_summary_usage_is_recorded_in_cost_ledger() {
    let root = temp_root("opencreative-provider-cost-compact");
    let (repositories, session_id) = setup_session(&root).await;
    let claim = repositories
        .controllers
        .claim_controller(&session_id, "client-a")
        .await
        .expect("申请 controller");
    let lease_epoch = claim.controller.expect("controller 租约").lease_epoch;
    let old = "旧".repeat(5_000);
    for (role, content) in [
        (MessageRole::User, format!("旧问题：{old}")),
        (MessageRole::Assistant, format!("旧回答：{old}")),
        (MessageRole::User, "保留问题".to_owned()),
        (MessageRole::Assistant, "保留回答".to_owned()),
    ] {
        repositories
            .messages
            .append_message(MessageDraft::text(&session_id, role, content))
            .await
            .expect("写入消息");
    }

    let provider = Arc::new(MockProvider::new(vec![response_with_usage(
        "历史摘要",
        200,
        100,
    )]));
    let settings = HarnessSettings {
        keep_recent_tokens: 20,
        ..HarnessSettings::default()
    };
    let service = CoreService::with_provider_and_settings(
        repositories,
        TEST_AUTH_TOKEN,
        "0.1.0",
        provider as Arc<dyn ChatProvider>,
        settings,
    )
    .expect("创建 CoreService");
    let mut state = initialized_state(&service).await;
    let response = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(2),
                methods::SESSION_COMPACT,
                &SessionCompactParams {
                    session_id: session_id.clone(),
                    client_id: "client-a".to_owned(),
                    lease_epoch,
                    instructions: None,
                },
            )
            .expect("构造 session.compact"),
        )
        .await;
    let compacted: SessionCompactResult =
        serde_json::from_value(response.result.expect("session.compact 成功")).expect("解析结果");
    assert!(compacted.compacted);
    assert_eq!(compacted.summary, "历史摘要");

    let summary = service
        .cost_summary(CostQuery::default())
        .await
        .expect("查询账单汇总");
    assert_eq!(summary.requests, 1);
    assert_eq!(summary.input_tokens, 200);
    assert_eq!(summary.output_tokens, 100);
    assert_eq!(summary.total_cost_micros, 90);
    assert_eq!(summary.by_model["gpt-4o-mini"].total_cost_micros, 90);
}
