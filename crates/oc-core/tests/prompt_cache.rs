//! Prompt Cache 集成测试：Driver 计划、持久化 usage 与 runtime.cost 暴露。

mod common;

use std::sync::Arc;

use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::CoreService;
use oc_core::domain::models::CostQuery;
use oc_core::harness::{ChatProvider, ChatResponse, HarnessSettings, MockProvider, TokenUsage};
use oc_protocol::{
    RequestId, RpcRequest, RuntimeCostParams, RuntimeCostResult, TurnResultStatus, TurnStartParams,
    TurnStartResult, methods,
};

fn usage_response() -> ChatResponse {
    ChatResponse {
        content: Some("完成".to_owned()),
        usage: TokenUsage {
            input_tokens: 1_000,
            output_tokens: 100,
            cache_read_tokens: 400,
            cache_write_tokens: 100,
        },
        ..ChatResponse::default()
    }
}

async fn start_turn(service: &CoreService, session_id: &str, lease_epoch: u64) -> TurnStartResult {
    let mut state = initialized_state(service).await;
    let response = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(2),
                methods::TURN_START,
                &TurnStartParams {
                    attachments: Vec::new(),
                    session_id: session_id.to_owned(),
                    client_id: "client-a".to_owned(),
                    lease_epoch,
                    prompt: "缓存测试".to_owned(),
                },
            )
            .expect("构造 turn.start"),
        )
        .await;
    serde_json::from_value(response.result.expect("turn.start 成功")).expect("解析 turn")
}

#[tokio::test]
async fn driver_attaches_cache_plan_and_persists_cache_usage() {
    let root = temp_root("opencreative-prompt-cache");
    let (repositories, session_id) = setup_session(&root).await;
    let lease_epoch = repositories
        .controllers
        .claim_controller(&session_id, "client-a")
        .await
        .expect("申请 controller")
        .controller
        .expect("controller 租约")
        .lease_epoch;
    let provider = Arc::new(MockProvider::new(vec![usage_response()]));
    let service = CoreService::with_provider_and_settings(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "0.1.0",
        provider.clone() as Arc<dyn ChatProvider>,
        HarnessSettings::default(),
    )
    .expect("创建 CoreService");

    let result = start_turn(&service, &session_id, lease_epoch).await;
    assert_eq!(result.status, TurnResultStatus::Completed);

    let requests = provider.recorded_requests();
    let plan = requests[0].prompt_cache.as_ref().expect("应生成缓存计划");
    assert!(plan.stable_prefix);
    let key = plan.key.as_deref().expect("应生成稳定键");
    assert!(key.starts_with("opencreative:"));
    assert_eq!(key.len(), 45);

    let records = repositories
        .model_calls
        .list_by_session(&session_id)
        .await
        .expect("读取账单");
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].cache_read_tokens, 400);
    assert_eq!(records[0].cache_write_tokens, 100);
    assert_eq!(records[0].total_cost_micros, 165);

    let mut state = initialized_state(&service).await;
    let response = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(3),
                methods::RUNTIME_COST,
                &RuntimeCostParams {
                    session_id: Some(session_id.clone()),
                    ..RuntimeCostParams::default()
                },
            )
            .expect("构造 runtime.cost"),
        )
        .await;
    let cost: RuntimeCostResult =
        serde_json::from_value(response.result.expect("runtime.cost 成功")).expect("解析成本");
    assert_eq!(cost.cache_read_tokens, 400);
    assert_eq!(cost.cache_write_tokens, 100);
    assert_eq!(cost.total_cost_micros, 165);
    assert_eq!(cost.by_model[0].cache_read_tokens, 400);
    assert_eq!(cost.by_model[0].cache_write_tokens, 100);
    let summary = service
        .cost_summary(CostQuery {
            session_id: Some(session_id),
            ..CostQuery::default()
        })
        .await
        .expect("查询账单汇总");
    assert_eq!(summary.cache_read_tokens, 400);
    assert_eq!(summary.cache_write_tokens, 100);
}

#[tokio::test]
async fn disabled_prompt_cache_omits_request_plan() {
    let root = temp_root("opencreative-prompt-cache-disabled");
    let (repositories, session_id) = setup_session(&root).await;
    let lease_epoch = repositories
        .controllers
        .claim_controller(&session_id, "client-a")
        .await
        .expect("申请 controller")
        .controller
        .expect("controller 租约")
        .lease_epoch;
    let provider = Arc::new(MockProvider::new(vec![ChatResponse {
        content: Some("完成".to_owned()),
        ..ChatResponse::default()
    }]));
    let service = CoreService::with_provider_and_settings(
        repositories,
        TEST_AUTH_TOKEN,
        "0.1.0",
        provider.clone() as Arc<dyn ChatProvider>,
        HarnessSettings {
            prompt_cache_enabled: false,
            ..HarnessSettings::default()
        },
    )
    .expect("创建 CoreService");

    start_turn(&service, &session_id, lease_epoch).await;
    assert!(
        provider.recorded_requests()[0].prompt_cache.is_none(),
        "关闭配置后不得发送缓存字段"
    );
}
