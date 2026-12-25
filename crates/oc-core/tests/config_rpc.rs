//! 配置中心 RPC 契约测试：list/set/get/conflict/invalid/history/unset。

mod common;

use common::{TEST_AUTH_TOKEN, in_memory_repositories, initialized_state};
use oc_core::{CoreService, KEY_EXECUTION_ENVIRONMENT};
use oc_protocol::{
    ConfigGetParams, ConfigHistoryParams, ConfigHistoryResult, ConfigListParams, ConfigListResult,
    ConfigResolvedDto, ConfigSetParams, ConfigUnsetParams, ConfigUnsetResult, ConfigValueDto,
    JsonRpcErrorCode, RequestId, RpcRequest, methods,
};
use serde_json::json;

#[tokio::test]
async fn config_rpc_roundtrip_exposes_definitions_values_and_history() {
    let repositories = in_memory_repositories().await;
    let service = CoreService::new(repositories, TEST_AUTH_TOKEN, "0.1.0").expect("创建服务");
    let mut state = initialized_state(&service).await;

    let list = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(2),
                methods::CONFIG_LIST,
                &ConfigListParams {
                    category: Some("execution".to_owned()),
                    tag: None,
                },
            )
            .expect("list 请求"),
        )
        .await;
    let list: ConfigListResult =
        serde_json::from_value(list.result.expect("list 成功")).expect("解析 list");
    assert!(
        list.definitions
            .iter()
            .any(|definition| definition.config_key == KEY_EXECUTION_ENVIRONMENT)
    );

    let set = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(3),
                methods::CONFIG_SET,
                &ConfigSetParams {
                    config_key: KEY_EXECUTION_ENVIRONMENT.to_owned(),
                    scope_type: "user".to_owned(),
                    scope_id: String::new(),
                    value: json!("sandboxed"),
                    expected_version: None,
                    actor: "rpc-test".to_owned(),
                    reason: Some("RPC 切换".to_owned()),
                },
            )
            .expect("set 请求"),
        )
        .await;
    let stored: ConfigValueDto =
        serde_json::from_value(set.result.expect("set 成功")).expect("解析 set");
    assert_eq!(stored.version, 1);
    assert_eq!(stored.value, json!("sandboxed"));

    let get = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(4),
                methods::CONFIG_GET,
                &ConfigGetParams {
                    config_key: KEY_EXECUTION_ENVIRONMENT.to_owned(),
                    ..ConfigGetParams::default()
                },
            )
            .expect("get 请求"),
        )
        .await;
    let resolved: ConfigResolvedDto =
        serde_json::from_value(get.result.expect("get 成功")).expect("解析 get");
    assert_eq!(resolved.value, json!("sandboxed"));
    assert_eq!(resolved.source_scope_type.as_deref(), Some("user"));
    assert_eq!(resolved.source_version, Some(1));

    let conflict = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(5),
                methods::CONFIG_SET,
                &ConfigSetParams {
                    config_key: KEY_EXECUTION_ENVIRONMENT.to_owned(),
                    scope_type: "user".to_owned(),
                    scope_id: String::new(),
                    value: json!("native"),
                    expected_version: Some(9),
                    actor: "rpc-test".to_owned(),
                    reason: None,
                },
            )
            .expect("conflict 请求"),
        )
        .await;
    assert_eq!(
        conflict.error.expect("版本冲突").code,
        JsonRpcErrorCode::CONFLICT
    );

    let invalid = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(6),
                methods::CONFIG_SET,
                &ConfigSetParams {
                    config_key: KEY_EXECUTION_ENVIRONMENT.to_owned(),
                    scope_type: "user".to_owned(),
                    scope_id: String::new(),
                    value: json!("docker"),
                    expected_version: None,
                    actor: "rpc-test".to_owned(),
                    reason: None,
                },
            )
            .expect("invalid 请求"),
        )
        .await;
    assert_eq!(
        invalid.error.expect("非法值").code,
        JsonRpcErrorCode::INVALID_PARAMS
    );

    let history = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(7),
                methods::CONFIG_HISTORY,
                &ConfigHistoryParams {
                    config_key: KEY_EXECUTION_ENVIRONMENT.to_owned(),
                    limit: None,
                },
            )
            .expect("history 请求"),
        )
        .await;
    let history: ConfigHistoryResult =
        serde_json::from_value(history.result.expect("history 成功")).expect("解析 history");
    assert_eq!(history.entries.len(), 1);
    assert_eq!(history.entries[0].actor, "rpc-test");

    let unset = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(8),
                methods::CONFIG_UNSET,
                &ConfigUnsetParams {
                    config_key: KEY_EXECUTION_ENVIRONMENT.to_owned(),
                    scope_type: "user".to_owned(),
                    scope_id: String::new(),
                },
            )
            .expect("unset 请求"),
        )
        .await;
    let unset: ConfigUnsetResult =
        serde_json::from_value(unset.result.expect("unset 成功")).expect("解析 unset");
    assert!(unset.removed);
}
