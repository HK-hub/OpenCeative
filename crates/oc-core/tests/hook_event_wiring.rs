//! 新增 Hook 事件生产接线测试：指令、文件变更、权限拒绝、模型切换、配置重载与通知。

mod common;

use std::fs;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use common::harness_support::{final_response, tool_response};
use common::{TEST_AUTH_TOKEN, setup_session, temp_root};
use oc_core::CoreService;
use oc_core::config_system::{
    ConfigScopeType, ConfigService, ConfigWrite, DefaultConfigValidator, KEY_HOOKS_COMMANDS,
};
use oc_core::harness::{
    AgentLoopDeps, AutoApprovalGateway, BackgroundStartRequest, ChatProvider, ChatResponse,
    Harness, HarnessSettings, HookContext, HookEvent, HookOutcome, HookPayload, HookRegistry,
    InMemoryToolRegistry, MockProvider, NativeExecutionEnvironment, ProviderError,
    RecoverySettings, RulePolicyEvaluator, StateMachineAgentLoop, SyncEventListener,
    default_code_rules,
};
use oc_protocol::{ApprovalDecision, MessageRole, TurnResultStatus, tools};
use serde_json::json;

const MARKER_CONTENT: &str = "config-changed";
/// 通过 Hook 命令 `env` 注入给子进程的标记路径变量名。
const MARKER_ENV: &str = "OC_TEST_CONFIG_CHANGE_MARKER";
/// 由 Hook 子进程精确调用的辅助测试名。
const MARKER_WRITER_TEST: &str = "config_change_marker_writer";
const WAIT_ATTEMPTS: usize = 400;
const WAIT_INTERVAL: Duration = Duration::from_millis(10);

fn capture_hook(registry: &HookRegistry) -> Arc<Mutex<Vec<HookContext>>> {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&captured);
    registry.register(Arc::new(SyncEventListener::new(
        "capture",
        move |context| {
            sink.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(context.clone());
            HookOutcome::continue_()
        },
    )));
    captured
}

fn captured_events(captured: &Arc<Mutex<Vec<HookContext>>>) -> Vec<HookEvent> {
    captured
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .map(HookContext::event)
        .collect()
}

/// 由 Hook 子进程以 `--exact config_change_marker_writer --ignored` 调用：
/// 把标记写入环境变量指定的路径。普通测试运行不会执行（`#[ignore]`），
/// 从而避免依赖 PowerShell/sh 等外部 shell 在 CI 上的启动耗时与转义差异。
#[test]
#[ignore = "仅供 ConfigChange Hook 子进程调用"]
fn config_change_marker_writer() {
    let path = std::env::var(MARKER_ENV).expect("缺少标记路径环境变量");
    fs::write(path, MARKER_CONTENT).expect("写入 ConfigChange 标记");
}

/// 构造 Hook 命令：直接执行当前测试二进制并精确运行辅助测试，避免外部 shell。
fn marker_hook_command() -> Vec<String> {
    let exe = std::env::current_exe().expect("定位当前测试二进制");
    vec![
        exe.to_string_lossy().into_owned(),
        "--exact".to_owned(),
        MARKER_WRITER_TEST.to_owned(),
        "--ignored".to_owned(),
    ]
}

fn echo_command() -> (String, Vec<String>) {
    #[cfg(windows)]
    {
        (
            "cmd".to_owned(),
            vec!["/C".to_owned(), "echo background".to_owned()],
        )
    }
    #[cfg(not(windows))]
    {
        (
            "/bin/sh".to_owned(),
            vec!["-c".to_owned(), "echo background".to_owned()],
        )
    }
}

#[tokio::test]
async fn turn_emits_instructions_loaded_and_file_changed() {
    let root = temp_root("oc-hook-events-turn");
    let (repositories, session_id) = setup_session(&root).await;
    fs::write(
        root.join("project").join("AGENTS.md"),
        "仓库约定：保持测试通过。",
    )
    .expect("写入 AGENTS.md");
    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call_write",
            tools::WRITE_FILE,
            r#"{"path":"a.txt","content":"hello"}"#,
        ),
        final_response("完成"),
    ]));
    let harness = Harness::new(
        &repositories,
        provider as Arc<dyn ChatProvider>,
        HarnessSettings::default(),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    let captured = capture_hook(&harness.hooks);
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let result = driver
        .run_turn(&session_id, "写入文件".to_owned(), rx)
        .await
        .expect("turn 应完成");
    assert_eq!(result.status, TurnResultStatus::Completed);
    let contexts = captured
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    assert!(contexts.iter().any(|context| {
        context.event() == HookEvent::InstructionsLoaded
            && matches!(
                context.payload(),
                HookPayload::Instructions(payload)
                    if payload.file_path.ends_with("AGENTS.md")
                        && payload.memory_type == "Project"
                        && payload.load_reason == "session_start"
            )
    }));
    assert!(contexts.iter().any(|context| {
        context.event() == HookEvent::FileChanged
            && matches!(
                context.payload(),
                HookPayload::FileChanged(payload)
                    if payload.path == "a.txt"
                        && payload.operation == "write"
                        && payload.tool == tools::WRITE_FILE
            )
    }));
}

#[tokio::test]
async fn denied_approval_emits_permission_denied_without_side_effect() {
    let root = temp_root("oc-hook-events-denied");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call_write",
            tools::WRITE_FILE,
            r#"{"path":"denied.txt","content":"x"}"#,
        ),
        final_response("已处理拒绝"),
    ]));
    let harness = Harness::new(
        &repositories,
        provider as Arc<dyn ChatProvider>,
        HarnessSettings::default(),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Deny)),
    )
    .expect("装配 Harness");
    let captured = capture_hook(&harness.hooks);
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "写入文件".to_owned(), rx)
        .await
        .expect("拒绝工具后 turn 仍应完成");
    assert!(!root.join("project").join("denied.txt").exists());
    let contexts = captured
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    assert!(contexts.iter().any(|context| {
        context.event() == HookEvent::PermissionDenied
            && matches!(
                context.payload(),
                HookPayload::Permission(payload)
                    if payload.tool_name == tools::WRITE_FILE
                        && payload.reason.is_some()
                        && payload.decision.as_deref() == Some("deny")
            )
    }));
}

#[tokio::test]
async fn overloaded_fallback_emits_pre_and_post_model_switch() {
    let root = temp_root("oc-hook-events-switch");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(Vec::new()));
    provider.push_error(ProviderError::Overloaded {
        retry_after_ms: None,
        attempts: 3,
    });
    provider.push_response(ChatResponse {
        content: Some("fallback done".to_owned()),
        finish_reason: Some("stop".to_owned()),
        ..ChatResponse::default()
    });
    let hooks = Arc::new(HookRegistry::empty());
    let captured = capture_hook(&hooks);
    let settings = HarnessSettings {
        recovery: RecoverySettings {
            fallback_models: vec!["fallback-model".to_owned()],
            ..RecoverySettings::default()
        },
        ..HarnessSettings::default()
    };
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let driver = StateMachineAgentLoop::new(AgentLoopDeps {
        repositories: repositories.clone(),
        provider: provider_dyn,
        tools: Arc::new(InMemoryToolRegistry::builtin_code()),
        policy: Arc::new(RulePolicyEvaluator::new(default_code_rules())),
        approvals: Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
        settings: Arc::new(settings),
        hooks: Arc::clone(&hooks),
    });
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "过载测试".to_owned(), rx)
        .await
        .expect("fallback 后应完成");
    assert_eq!(provider.recorded_requests()[1].model, "fallback-model");
    let events = captured_events(&captured);
    assert!(events.contains(&HookEvent::PreModelSwitch));
    assert!(events.contains(&HookEvent::PostModelSwitch));
}

#[tokio::test]
async fn pre_model_switch_hook_can_block_fallback() {
    let root = temp_root("oc-hook-events-switch-block");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(Vec::new()));
    provider.push_error(ProviderError::Overloaded {
        retry_after_ms: None,
        attempts: 3,
    });
    provider.push_response(ChatResponse {
        content: Some("should not run".to_owned()),
        finish_reason: Some("stop".to_owned()),
        ..ChatResponse::default()
    });
    let hooks = Arc::new(HookRegistry::empty());
    hooks.register(Arc::new(oc_core::harness::RecordingHook::new(
        "block-switch",
        Some(HookEvent::PreModelSwitch),
        "禁止切换",
    )));
    let settings = HarnessSettings {
        recovery: RecoverySettings {
            fallback_models: vec!["fallback-model".to_owned()],
            ..RecoverySettings::default()
        },
        ..HarnessSettings::default()
    };
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let driver = StateMachineAgentLoop::new(AgentLoopDeps {
        repositories,
        provider: provider_dyn,
        tools: Arc::new(InMemoryToolRegistry::builtin_code()),
        policy: Arc::new(RulePolicyEvaluator::new(default_code_rules())),
        approvals: Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
        settings: Arc::new(settings),
        hooks,
    });
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let error = driver
        .run_turn(&session_id, "过载测试".to_owned(), rx)
        .await
        .expect_err("PreModelSwitch 阻断后不得切换模型");
    assert_eq!(error.failure_code(), "provider_overloaded");
    assert_eq!(provider.recorded_requests().len(), 1);
}

#[tokio::test]
async fn reload_emits_config_change_command_hook() {
    let root = temp_root("oc-hook-events-config");
    let repositories = common::in_memory_repositories().await;
    let marker = root.join("config-change.marker");
    let config = ConfigService::new(
        repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    );
    config
        .set(ConfigWrite {
            config_key: KEY_HOOKS_COMMANDS.to_owned(),
            scope_type: ConfigScopeType::User,
            scope_id: String::new(),
            value: json!([{
                "id": "config-change-marker",
                "enabled": true,
                "events": ["ConfigChange"],
                "command": marker_hook_command(),
                "env": {
                    (MARKER_ENV): marker.to_string_lossy().into_owned()
                },
                "timeout_ms": 15_000
            }]),
            expected_version: None,
            actor: "test".to_owned(),
            reason: None,
        })
        .await
        .expect("写入 ConfigChange 命令 Hook");
    let provider = Arc::new(MockProvider::new(Vec::new()));
    let service = CoreService::with_provider(
        repositories,
        TEST_AUTH_TOKEN,
        "test",
        provider as Arc<dyn ChatProvider>,
    )
    .expect("创建 CoreService");
    service.reload_settings().await.expect("配置重载成功");
    assert_eq!(
        fs::read_to_string(&marker)
            .expect("读取 ConfigChange 标记")
            .trim(),
        MARKER_CONTENT
    );
}

#[tokio::test]
async fn background_completion_emits_notification() {
    let root = temp_root("oc-hook-events-notification");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![final_response("后台已完成")]));
    let harness = Harness::new(
        &repositories,
        provider as Arc<dyn ChatProvider>,
        HarnessSettings::default(),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    let captured = capture_hook(&harness.hooks);
    let (program, args) = echo_command();
    harness
        .background
        .start(
            Arc::new(NativeExecutionEnvironment),
            BackgroundStartRequest {
                session_id: session_id.clone(),
                program,
                args,
                cwd: std::env::current_dir().expect("当前目录"),
            },
        )
        .await
        .expect("启动后台任务");
    for _ in 0..WAIT_ATTEMPTS {
        if captured_events(&captured).contains(&HookEvent::Notification) {
            break;
        }
        tokio::time::sleep(WAIT_INTERVAL).await;
    }
    assert!(captured_events(&captured).contains(&HookEvent::Notification));
    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息");
    assert!(messages.iter().any(|message| {
        message.role == MessageRole::User && message.content.contains("background-task-result")
    }));
}
