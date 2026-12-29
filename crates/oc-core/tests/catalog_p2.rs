//! P2 管理 RPC：模型目录、Cron 与后台任务。

mod common;

use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::CoreService;
use oc_core::harness::cron::CronCreateRequest;
use oc_protocol::{
    BackgroundListParams, CronDeleteParams, CronDeleteResult, CronListParams, CronListResult,
    JsonRpcErrorCode, ModelListParams, ModelListResult, RequestId, RpcRequest, RpcResponse,
    methods,
};
use serde_json::json;

async fn call(
    service: &CoreService,
    state: &mut oc_core::ConnectionState,
    id: i64,
    method: &str,
    params: serde_json::Value,
) -> RpcResponse {
    service
        .handle(
            state,
            RpcRequest::from_params(RequestId::Integer(id), method, &params).expect("构造请求"),
        )
        .await
}

#[tokio::test]
async fn model_list_merges_configured_entries() {
    let root = temp_root("oc-p2-model-list");
    let (repositories, _session_id) = setup_session(&root).await;
    let service = CoreService::new(repositories, TEST_AUTH_TOKEN, "test").expect("CoreService");
    let mut state = initialized_state(&service).await;
    let descriptor = json!({
        "id": "custom-model",
        "aliases": ["cm"],
        "provider": "openai_chat",
        "capabilities": {
            "context_window": 64000,
            "max_output_tokens": 4096,
            "supports_tools": true,
            "supports_streaming": true,
            "supports_reasoning": false,
            "supports_vision": true,
            "supports_json_schema": true,
            "supports_prompt_cache": true
        },
        "input_cost_per_million": 1.0,
        "output_cost_per_million": 2.0,
        "cache_read_cost_per_million": 0.5,
        "cache_write_cost_per_million": 0.0
    });
    let set = call(
        &service,
        &mut state,
        1,
        methods::CONFIG_SET,
        json!({
            "config_key": "provider.model_catalog",
            "scope_type": "user",
            "scope_id": "",
            "value": [descriptor]
        }),
    )
    .await;
    assert!(set.error.is_none(), "{set:?}");

    let listed = call(
        &service,
        &mut state,
        2,
        methods::MODEL_LIST,
        serde_json::to_value(ModelListParams { refresh: false }).expect("序列化"),
    )
    .await;
    assert!(listed.error.is_none(), "{listed:?}");
    let result: ModelListResult =
        serde_json::from_value(listed.result.expect("result")).expect("解析模型列表");
    assert!(
        result
            .models
            .iter()
            .any(|model| model.id == "custom-model" && model.capabilities.context_window == 64_000)
    );
}

#[tokio::test]
async fn cron_and_background_management_rpcs_roundtrip() {
    let root = temp_root("oc-p2-cron-rpc");
    let (repositories, session_id) = setup_session(&root).await;
    let service = CoreService::new(repositories, TEST_AUTH_TOKEN, "test").expect("CoreService");
    let mut state = initialized_state(&service).await;
    let schedule = service
        .cron_scheduler()
        .create(CronCreateRequest {
            session_id: session_id.clone(),
            cron: "0 * * * *".to_owned(),
            prompt: "检查构建".to_owned(),
            recurring: true,
            timezone: Some("UTC".to_owned()),
            name: Some("hourly".to_owned()),
        })
        .await
        .expect("创建 Cron");

    let listed = call(
        &service,
        &mut state,
        10,
        methods::CRON_LIST,
        serde_json::to_value(CronListParams {
            session_id: session_id.clone(),
        })
        .expect("序列化"),
    )
    .await;
    assert!(listed.error.is_none(), "{listed:?}");
    let result: CronListResult =
        serde_json::from_value(listed.result.expect("result")).expect("解析 Cron 列表");
    assert_eq!(result.schedules.len(), 1);
    assert_eq!(result.schedules[0].id, schedule.id);
    assert_eq!(result.schedules[0].timezone, "UTC");

    let deleted = call(
        &service,
        &mut state,
        11,
        methods::CRON_DELETE,
        serde_json::to_value(CronDeleteParams {
            session_id,
            schedule_id: schedule.id,
        })
        .expect("序列化"),
    )
    .await;
    assert!(deleted.error.is_none(), "{deleted:?}");
    let result: CronDeleteResult =
        serde_json::from_value(deleted.result.expect("result")).expect("解析删除结果");
    assert!(result.deleted);

    let background = call(
        &service,
        &mut state,
        12,
        methods::BACKGROUND_LIST,
        serde_json::to_value(BackgroundListParams {
            session_id: "missing".to_owned(),
        })
        .expect("序列化"),
    )
    .await;
    assert_eq!(
        background.error.expect("不存在会话应返回错误").code,
        JsonRpcErrorCode::NOT_FOUND
    );
}
