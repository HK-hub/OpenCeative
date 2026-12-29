//! 墙钟预算中止、用量快照与 runtime.cost RPC 运行时测试。

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_agent::AgentSettings;
use oc_core::CoreService;
use oc_core::harness::{
    CancelToken, ChatProvider, ChatRequest, ChatResponse, HarnessSettings, MockProvider,
    ProviderError, ProviderFuture, ProviderStream, ProviderToolCall, TokenUsage,
};
use oc_protocol::{
    EventKind, RequestId, RpcRequest, RuntimeCostParams, RuntimeCostResult, TurnStartParams,
    TurnStartResult, methods,
};

struct PendingProvider;

impl ChatProvider for PendingProvider {
    fn stream(
        &self,
        _request: ChatRequest,
        _cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<ProviderStream, ProviderError>> {
        Box::pin(
            async move { std::future::pending::<Result<ProviderStream, ProviderError>>().await },
        )
    }
}

#[tokio::test]
async fn wall_time_budget_cancels_pending_model_call() {
    let root = temp_root("opencreative-budget-wall");
    let (repositories, session_id) = setup_session(&root).await;
    let claim = repositories
        .controllers
        .claim_controller(&session_id, "client-a")
        .await
        .expect("申请 controller");
    let lease_epoch = claim.controller.expect("租约").lease_epoch;
    let settings = HarnessSettings {
        agent: AgentSettings {
            max_wall_time_ms: 15,
            ..AgentSettings::default()
        },
        ..HarnessSettings::default()
    };
    let service = CoreService::with_provider_and_settings(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "0.1.0",
        Arc::new(PendingProvider),
        settings,
    )
    .expect("创建服务");
    let mut state = initialized_state(&service).await;
    let rpc = tokio::time::timeout(
        Duration::from_secs(2),
        service.handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(2),
                methods::TURN_START,
                &TurnStartParams {
                    attachments: Vec::new(),
                    session_id: session_id.clone(),
                    client_id: "client-a".to_owned(),
                    lease_epoch,
                    prompt: "慢请求".to_owned(),
                },
            )
            .expect("turn.start"),
        ),
    )
    .await
    .expect("墙钟预算必须在测试超时前终止调用");
    assert!(rpc.error.is_some());
    let events = repositories
        .events
        .list_events(&session_id, 0, 100)
        .await
        .expect("读取事件");
    assert!(events.events.iter().any(|event| {
        event.kind == EventKind::TurnFailed
            && event.payload["reason"] == "wall_time_budget_exhausted"
    }));
}

#[tokio::test]
async fn success_turn_persists_budget_snapshot_and_runtime_cost_rpc() {
    let root = temp_root("opencreative-budget-snapshot");
    let (repositories, session_id) = setup_session(&root).await;
    let claim = repositories
        .controllers
        .claim_controller(&session_id, "client-a")
        .await
        .expect("申请 controller");
    let lease_epoch = claim.controller.expect("租约").lease_epoch;
    let provider = Arc::new(MockProvider::new(vec![
        ChatResponse {
            content: Some(String::new()),
            tool_calls: vec![ProviderToolCall {
                id: "call_1".to_owned(),
                name: oc_protocol::tools::LIST_DIR.to_owned(),
                arguments: "{}".to_owned(),
            }],
            usage: TokenUsage {
                input_tokens: 20,
                output_tokens: 10,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
            },
            ..ChatResponse::default()
        },
        ChatResponse {
            content: Some("完成".to_owned()),
            usage: TokenUsage {
                input_tokens: 30,
                output_tokens: 20,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
            },
            ..ChatResponse::default()
        },
    ]));
    let service = CoreService::with_provider(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "0.1.0",
        provider as Arc<dyn ChatProvider>,
    )
    .expect("创建服务");
    let mut state = initialized_state(&service).await;
    let rpc = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(2),
                methods::TURN_START,
                &TurnStartParams {
                    attachments: Vec::new(),
                    session_id: session_id.clone(),
                    client_id: "client-a".to_owned(),
                    lease_epoch,
                    prompt: "列出目录".to_owned(),
                },
            )
            .expect("turn.start"),
        )
        .await;
    let result: TurnStartResult =
        serde_json::from_value(rpc.result.expect("turn 成功")).expect("解析结果");

    let snapshot = repositories
        .run_snapshots
        .load(&result.run_id)
        .await
        .expect("读取快照")
        .expect("快照存在");
    assert_eq!(snapshot.version, 2);
    assert!(snapshot.completed);
    assert_eq!(snapshot.model_calls, 2);
    assert_eq!(snapshot.tool_calls, 1);
    assert_eq!(snapshot.total_tokens, 80);
    assert_eq!(snapshot.output_tokens, 30);
    let ledger = repositories
        .model_calls
        .list_by_session(&session_id)
        .await
        .expect("读取账单");
    assert_eq!(ledger.len(), 2);
    assert_eq!(
        snapshot.cost_micros,
        ledger
            .iter()
            .map(|record| record.total_cost_micros)
            .sum::<u64>()
    );
    assert!(ledger.iter().all(|record| record.provider == "openai_chat"));

    let mut cost_state = initialized_state(&service).await;
    let cost_rpc = service
        .handle(
            &mut cost_state,
            RpcRequest::from_params(
                RequestId::Integer(3),
                methods::RUNTIME_COST,
                &RuntimeCostParams {
                    session_id: Some(session_id.clone()),
                    ..RuntimeCostParams::default()
                },
            )
            .expect("runtime.cost"),
        )
        .await;
    let cost: RuntimeCostResult =
        serde_json::from_value(cost_rpc.result.expect("runtime.cost 成功")).expect("解析成本");
    assert_eq!(cost.requests, 2);
    assert_eq!(cost.input_tokens, 50);
    assert_eq!(cost.output_tokens, 30);
    assert_eq!(cost.total_cost_micros, snapshot.cost_micros);
    assert_eq!(cost.by_model.len(), 1);
    assert_eq!(cost.by_model[0].model, "gpt-4o-mini");
}
