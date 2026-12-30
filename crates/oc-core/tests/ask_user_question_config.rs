//! AskUserQuestion 配置测试：配置种子、关闭开关隐藏工具与超时校验失败路径。

mod common;

use std::sync::Arc;

use common::harness_support::final_response;
use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::config_system::{
    ConfigFilter, ConfigResolver, ConfigService, ConfigWrite, DefaultConfigValidator,
    KEY_QUESTION_ENABLED, KEY_QUESTION_TIMEOUT_MS,
};
use oc_core::harness::HarnessSettings;
use oc_core::harness::MockProvider;
use oc_core::{ConfigScopeType, CoreService};
use oc_protocol::{RequestId, RpcRequest, TurnStartParams, methods, tools};
use serde_json::json;

#[tokio::test]
async fn prompt_and_question_seeds_are_queryable() {
    let repositories = common::in_memory_repositories().await;
    let service = ConfigService::new(
        repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    );
    let prompt = service
        .list_definitions(ConfigFilter {
            category: Some("prompt".to_owned()),
            tag: None,
        })
        .await
        .expect("查询 prompt 配置");
    assert_eq!(prompt.len(), 10, "五模式身份与装配模板共 10 条");
    let question = service
        .list_definitions(ConfigFilter {
            category: Some("question".to_owned()),
            tag: None,
        })
        .await
        .expect("查询 question 配置");
    assert_eq!(question.len(), 2, "question.enabled/timeout_ms 共 2 条");
    let resolved = service
        .resolve(KEY_QUESTION_ENABLED, &oc_core::EffectiveScope::default())
        .await
        .expect("解析默认开关");
    assert_eq!(resolved.value, json!(true));
    let timeout = service
        .resolve(KEY_QUESTION_TIMEOUT_MS, &oc_core::EffectiveScope::default())
        .await
        .expect("解析默认超时");
    assert_eq!(timeout.value, json!(0), "默认 0 表示不超时");
    assert!(
        HarnessSettings::default().question.timeout_ms.is_none(),
        "默认设置必须不超时"
    );
}

#[tokio::test]
async fn disabling_question_hides_tool_and_invalid_timeout_fails_reload() {
    let root = temp_root("oc-question-config");
    let (repositories, session_id) = setup_session(&root).await;
    let config = ConfigService::new(
        repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    );
    config
        .set(ConfigWrite {
            config_key: KEY_QUESTION_ENABLED.to_owned(),
            scope_type: ConfigScopeType::User,
            scope_id: String::new(),
            value: json!(false),
            expected_version: None,
            actor: "test".to_owned(),
            reason: None,
        })
        .await
        .expect("关闭用户提问");
    let provider = Arc::new(MockProvider::new(vec![final_response("完成")]));
    let service = CoreService::with_provider(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "test",
        provider.clone(),
    )
    .expect("CoreService");
    let epoch = repositories
        .controllers
        .claim_controller(&session_id, "client-a")
        .await
        .expect("申请 controller")
        .controller
        .expect("controller 租约")
        .lease_epoch;
    let mut state = initialized_state(&service).await;
    let response = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(2),
                methods::TURN_START,
                &TurnStartParams {
                    attachments: Vec::new(),
                    session_id,
                    client_id: "client-a".to_owned(),
                    lease_epoch: epoch,
                    prompt: "检查工具列表".to_owned(),
                },
            )
            .expect("turn.start"),
        )
        .await;
    assert!(response.error.is_none(), "{response:?}");
    let request = provider
        .recorded_requests()
        .into_iter()
        .next()
        .expect("模型请求");
    assert!(
        request
            .tools
            .iter()
            .all(|definition| definition.name != tools::ASK_USER_QUESTION),
        "关闭开关后模型不得看到 ask_user_question"
    );

    config
        .set(ConfigWrite {
            config_key: KEY_QUESTION_TIMEOUT_MS.to_owned(),
            scope_type: ConfigScopeType::User,
            scope_id: String::new(),
            value: json!(10),
            expected_version: None,
            actor: "test".to_owned(),
            reason: None,
        })
        .await
        .expect("配置中心允许写入 10ms（运行时解析校验范围）");
    let error = service
        .reload_settings()
        .await
        .expect_err("1..999ms 必须在运行时解析阶段拒绝");
    assert!(error.to_string().contains("question.timeout_ms"), "{error}");
}
