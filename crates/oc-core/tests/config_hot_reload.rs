//! 配置热加载集成测试：Outbox 驱动、turn 快照隔离、工具上限、失败收敛与重启项。

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use common::harness_support::{final_response, tool_response};
use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::config_system::{
    ConfigScopeType, ConfigService, ConfigWrite, DefaultConfigValidator, EffectiveScope,
    KEY_HARNESS_DEFAULT_MODEL, KEY_OUTBOX_BATCH_SIZE, KEY_PROVIDER_OPENAI_BASE_URL,
    KEY_PROVIDER_RETRY_BASE_DELAY_MS, KEY_SKILLS_ENABLED, KEY_SUBAGENT_MAX_CONCURRENT,
    KEY_TOOLS_MAX_TOOL_OUTPUT_CHARS,
};
use oc_core::harness::{
    CancelToken, ChatProvider, ChatRequest, ChatResponse, HarnessSettings, MockProvider,
    ProviderError, ProviderFuture, ProviderStream, SettingsOverrides,
};
use oc_core::{CoreConfig, CoreService, Repositories, RuntimeConfig};
use oc_protocol::{
    MessageRole, RequestId, RpcRequest, RpcResponse, TurnStartParams, methods, tools,
};
use serde_json::{Value, json};

struct BlockingFirstProvider {
    inner: MockProvider,
    first_started: tokio::sync::Notify,
    release_first: tokio::sync::Notify,
    calls: AtomicUsize,
}

impl BlockingFirstProvider {
    fn new(responses: Vec<ChatResponse>) -> Self {
        Self {
            inner: MockProvider::new(responses),
            first_started: tokio::sync::Notify::new(),
            release_first: tokio::sync::Notify::new(),
            calls: AtomicUsize::new(0),
        }
    }

    fn recorded_requests(&self) -> Vec<ChatRequest> {
        self.inner.recorded_requests()
    }

    async fn wait_first_started(&self) {
        tokio::time::timeout(Duration::from_secs(5), self.first_started.notified())
            .await
            .expect("首次模型调用应在超时前开始");
    }

    fn release_first(&self) {
        self.release_first.notify_one();
    }
}

impl ChatProvider for BlockingFirstProvider {
    fn stream(
        &self,
        request: ChatRequest,
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<ProviderStream, ProviderError>> {
        Box::pin(async move {
            let call = self.calls.fetch_add(1, Ordering::SeqCst);
            if call == 0 {
                self.first_started.notify_one();
                self.release_first.notified().await;
            }
            self.inner.stream(request, cancel).await
        })
    }
}

async fn write_config(repositories: &Repositories, key: &str, value: Value) {
    let service = ConfigService::new(
        repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    );
    service
        .set(ConfigWrite {
            config_key: key.to_owned(),
            scope_type: ConfigScopeType::User,
            scope_id: String::new(),
            value,
            expected_version: None,
            actor: "config-hot-reload-test".to_owned(),
            reason: None,
        })
        .await
        .expect("写入配置");
}

async fn turn_start(
    service: &CoreService,
    state: &mut oc_core::ConnectionState,
    session_id: &str,
    lease_epoch: u64,
    prompt: &str,
) -> RpcResponse {
    service
        .handle(
            state,
            RpcRequest::from_params(
                RequestId::Integer(2),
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
        .await
}

#[tokio::test]
async fn hot_reload_applies_to_next_turn_and_keeps_inflight_snapshot() {
    let root = temp_root("oc-config-reload-turn");
    let (repositories, session_id) = setup_session(&root).await;
    let claim = repositories
        .controllers
        .claim_controller(&session_id, "client-a")
        .await
        .expect("申请 controller");
    let lease_epoch = claim.controller.expect("租约").lease_epoch;
    let initial_model = HarnessSettings::default().default_model;
    let provider = Arc::new(BlockingFirstProvider::new(vec![
        tool_response("call_1", tools::LIST_DIR, "{}"),
        final_response("first turn done"),
        final_response("second turn done"),
    ]));
    let service = Arc::new(
        CoreService::with_provider_and_settings(
            repositories.clone(),
            TEST_AUTH_TOKEN,
            "0.1.0",
            Arc::clone(&provider) as Arc<dyn ChatProvider>,
            HarnessSettings::default(),
        )
        .expect("创建服务"),
    );
    let mut state1 = initialized_state(&service).await;
    let service_turn1 = Arc::clone(&service);
    let session_for_turn1 = session_id.clone();
    let turn1 = tokio::spawn(async move {
        turn_start(
            &service_turn1,
            &mut state1,
            &session_for_turn1,
            lease_epoch,
            "first turn",
        )
        .await
    });

    provider.wait_first_started().await;
    write_config(
        &repositories,
        KEY_HARNESS_DEFAULT_MODEL,
        json!("reloaded-model"),
    )
    .await;
    let report = service.dispatch_outbox_once().await.expect("分发 outbox");
    assert!(report.dispatched >= 1);
    assert_eq!(service.current_settings().default_model, "reloaded-model");
    assert_eq!(service.settings_reload_status().generation, 2);

    provider.release_first();
    let response1 = turn1.await.expect("turn1 任务");
    assert!(
        response1.error.is_none(),
        "turn1 应完成：{:?}",
        response1.error
    );

    let mut state2 = initialized_state(&service).await;
    let response2 = turn_start(
        &service,
        &mut state2,
        &session_id,
        lease_epoch,
        "second turn",
    )
    .await;
    assert!(
        response2.error.is_none(),
        "turn2 应完成：{:?}",
        response2.error
    );

    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[0].model, initial_model);
    assert_eq!(
        requests[1].model, initial_model,
        "turn1 工具后的后续模型步仍使用 turn 启动快照"
    );
    assert_eq!(requests[2].model, "reloaded-model");
}

#[tokio::test]
async fn hot_reload_updates_tool_output_limit_for_next_tool_call() {
    let root = temp_root("oc-config-reload-tool");
    let (repositories, session_id) = setup_session(&root).await;
    std::fs::write(root.join("project").join("large.txt"), "x".repeat(200)).expect("写入测试文件");
    let claim = repositories
        .controllers
        .claim_controller(&session_id, "client-a")
        .await
        .expect("申请 controller");
    let lease_epoch = claim.controller.expect("租约").lease_epoch;
    let provider = Arc::new(MockProvider::new(vec![
        tool_response("call_1", tools::READ_FILE, r#"{"path":"large.txt"}"#),
        final_response("done"),
    ]));
    let service = CoreService::with_provider_and_settings(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "0.1.0",
        provider as Arc<dyn ChatProvider>,
        HarnessSettings::default(),
    )
    .expect("创建服务");

    write_config(&repositories, KEY_TOOLS_MAX_TOOL_OUTPUT_CHARS, json!(20)).await;
    let report = service.dispatch_outbox_once().await.expect("分发 outbox");
    assert!(report.dispatched >= 1);
    assert_eq!(service.current_settings().max_tool_output_chars, 20);

    let mut state = initialized_state(&service).await;
    let response = turn_start(&service, &mut state, &session_id, lease_epoch, "读取文件").await;
    assert!(
        response.error.is_none(),
        "turn 应完成：{:?}",
        response.error
    );

    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息");
    let tool_message = messages
        .iter()
        .find(|message| message.role == MessageRole::Tool)
        .expect("应存在工具结果消息");
    assert!(tool_message.content.contains("截断"));
    assert!(
        tool_message.content.chars().filter(|ch| *ch == 'x').count() <= 20,
        "工具输出应按新上限截断：{}",
        tool_message.content
    );
    assert!(tool_message.content.chars().count() < 200);
}

#[tokio::test]
async fn invalid_cross_field_config_keeps_last_good_settings() {
    let root = temp_root("oc-config-reload-invalid");
    let (repositories, _session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![]));
    let service = CoreService::with_provider_and_settings(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "0.1.0",
        provider as Arc<dyn ChatProvider>,
        HarnessSettings::default(),
    )
    .expect("创建服务");
    let before = service.current_settings();
    let before_generation = service.settings_reload_status().generation;

    // 绕过 ConfigService 校验直接写库，触发跨字段校验失败（base_delay > max_delay）。
    repositories
        .configs
        .set_value(ConfigWrite {
            config_key: KEY_PROVIDER_RETRY_BASE_DELAY_MS.to_owned(),
            scope_type: ConfigScopeType::User,
            scope_id: String::new(),
            value: json!(999_999),
            expected_version: None,
            actor: "config-hot-reload-test".to_owned(),
            reason: None,
        })
        .await
        .expect("原始写入配置");
    let report = service.dispatch_outbox_once().await.expect("分发 outbox");
    assert_eq!(report.dispatched, 1, "失败应被处理器收敛，不应重投");
    assert_eq!(report.retried, 0);

    let status = service.settings_reload_status();
    assert_eq!(status.generation, before_generation);
    assert!(status.last_error.is_some());
    assert_eq!(
        service.current_settings().default_model,
        before.default_model
    );
}

#[tokio::test]
async fn hot_reload_preserves_overrides_and_reports_persistent_restart_requirements() {
    let root = temp_root("oc-config-reload-restart");
    let (repositories, _session_id) = setup_session(&root).await;
    let config_service = ConfigService::new(
        repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    );
    let runtime = RuntimeConfig::resolve(&config_service, &EffectiveScope::default())
        .await
        .expect("解析启动运行时配置");
    let provider = Arc::new(MockProvider::new(vec![]));
    let service = CoreService::with_provider_and_runtime_config(
        repositories.clone(),
        CoreConfig::new(TEST_AUTH_TOKEN, "0.1.0"),
        provider as Arc<dyn ChatProvider>,
        runtime,
        SettingsOverrides::new().with_default_model("cli-override"),
    )
    .expect("创建服务");
    assert_eq!(service.current_settings().default_model, "cli-override");
    assert!(!service.settings_reload_status().restart_required.any());

    write_config(&repositories, KEY_HARNESS_DEFAULT_MODEL, json!("db-model")).await;
    service.dispatch_outbox_once().await.expect("分发 outbox");
    assert_eq!(
        service.current_settings().default_model,
        "cli-override",
        "启动覆盖在热重载后仍保持最高优先级"
    );
    assert!(!service.settings_reload_status().restart_required.any());

    write_config(
        &repositories,
        KEY_PROVIDER_OPENAI_BASE_URL,
        json!("https://api2.example.com/v1"),
    )
    .await;
    service.dispatch_outbox_once().await.expect("分发 outbox");
    assert!(service.settings_reload_status().restart_required.provider);

    write_config(&repositories, KEY_TOOLS_MAX_TOOL_OUTPUT_CHARS, json!(1024)).await;
    service.dispatch_outbox_once().await.expect("分发 outbox");
    let status = service.settings_reload_status();
    assert!(
        status.restart_required.provider,
        "需重启项相对启动基线持续存在，不因无关重载消失"
    );
    assert_eq!(service.current_settings().max_tool_output_chars, 1024);

    write_config(&repositories, KEY_SUBAGENT_MAX_CONCURRENT, json!(3)).await;
    service.dispatch_outbox_once().await.expect("分发 outbox");
    assert!(
        service
            .settings_reload_status()
            .restart_required
            .subagent_concurrency
    );

    write_config(&repositories, KEY_SKILLS_ENABLED, json!(false)).await;
    service.dispatch_outbox_once().await.expect("分发 outbox");
    assert!(
        service
            .settings_reload_status()
            .restart_required
            .tool_registration
    );

    write_config(&repositories, KEY_OUTBOX_BATCH_SIZE, json!(8)).await;
    service.dispatch_outbox_once().await.expect("分发 outbox");
    assert!(service.settings_reload_status().restart_required.outbox);
    assert!(service.settings_reload_status().restart_required.any());
}
