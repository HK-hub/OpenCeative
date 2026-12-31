//! Hook 配置中心测试：种子、默认值、标量覆盖、命令数组解析与非法值拒绝。

mod common;

use std::sync::Arc;

use oc_core::config_system::{
    ConfigFilter, ConfigService, ConfigWrite, DefaultConfigValidator, EffectiveScope,
    KEY_HOOKS_COMMANDS, KEY_HOOKS_ENABLED, KEY_HOOKS_LISTENER_FAILURE_MODE,
    KEY_HOOKS_LISTENER_TIMEOUT_MS, KEY_HOOKS_MAX_BACKGROUND_TASKS, KEY_HOOKS_MAX_CONTEXT_CHARS,
    KEY_HOOKS_PARALLEL_LISTENERS, KEY_HOOKS_REQUEST_FINISH_MAX_RETRIES,
    KEY_HOOKS_STOP_FEEDBACK_MAX_CHARS,
};
use oc_core::harness::HarnessSettings;
use oc_core::{ConfigScopeType, Repositories, RuntimeConfig};
use serde_json::json;

fn service(repositories: &Repositories) -> ConfigService {
    ConfigService::new(
        repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    )
}

async fn set_value(
    config: &ConfigService,
    key: &str,
    value: serde_json::Value,
) -> Result<(), oc_core::config_system::ConfigError> {
    config
        .set(ConfigWrite {
            config_key: key.to_owned(),
            scope_type: ConfigScopeType::User,
            scope_id: String::new(),
            value,
            expected_version: None,
            actor: "test".to_owned(),
            reason: None,
        })
        .await
        .map(|_| ())
}

#[tokio::test]
async fn hook_config_seeds_and_defaults_resolve_from_single_baseline() {
    let repositories = common::in_memory_repositories().await;
    let config = service(&repositories);
    let definitions = config
        .list_definitions(ConfigFilter {
            category: Some("hooks".to_owned()),
            tag: None,
        })
        .await
        .expect("查询 hooks 配置");
    assert_eq!(definitions.len(), 9, "hooks 分类应包含 9 条配置种子");
    let defaults = RuntimeConfig::resolve(&config, &EffectiveScope::default())
        .await
        .expect("默认配置可解析");
    assert_eq!(defaults.settings, HarnessSettings::default());
    assert!(defaults.settings.hooks.enabled);
    assert!(defaults.settings.hooks.parallel_listeners);
    assert_eq!(defaults.settings.hooks.max_background_tasks, 16);
    assert_eq!(defaults.settings.hooks.max_context_chars, 16_000);
    assert_eq!(defaults.settings.hooks.listener_timeout_ms, 10_000);
    assert_eq!(
        defaults.settings.hooks.listener_failure_mode.as_str(),
        "continue"
    );
    assert_eq!(defaults.settings.hooks.stop_feedback_max_chars, 4_000);
    assert_eq!(defaults.settings.hooks.request_finish_max_retries, 1);
}

#[tokio::test]
async fn hook_config_accepts_scalar_overrides_and_command_array() {
    let repositories = common::in_memory_repositories().await;
    let config = service(&repositories);
    set_value(
        &config,
        KEY_HOOKS_COMMANDS,
        json!([{
            "id": "audit",
            "enabled": true,
            "events": ["PreToolUse"],
            "command": ["echo", "ok"],
            "mode": "background"
        }]),
    )
    .await
    .expect("写入命令 Hook 数组");
    set_value(&config, KEY_HOOKS_MAX_CONTEXT_CHARS, json!(2048))
        .await
        .expect("写入上下文字符上限");
    set_value(&config, KEY_HOOKS_ENABLED, json!(false))
        .await
        .expect("写入 Hook 总开关");
    set_value(&config, KEY_HOOKS_PARALLEL_LISTENERS, json!(false))
        .await
        .expect("写入并行监听器策略");
    set_value(&config, KEY_HOOKS_MAX_BACKGROUND_TASKS, json!(4))
        .await
        .expect("写入后台任务上限");
    set_value(&config, KEY_HOOKS_LISTENER_TIMEOUT_MS, json!(2500))
        .await
        .expect("写入监听器超时");
    set_value(&config, KEY_HOOKS_LISTENER_FAILURE_MODE, json!("block"))
        .await
        .expect("写入失败策略");
    set_value(&config, KEY_HOOKS_STOP_FEEDBACK_MAX_CHARS, json!(800))
        .await
        .expect("写入 Stop 反馈上限");
    set_value(&config, KEY_HOOKS_REQUEST_FINISH_MAX_RETRIES, json!(3))
        .await
        .expect("写入 RequestFinish 重试上限");

    let runtime = RuntimeConfig::resolve(&config, &EffectiveScope::default())
        .await
        .expect("覆盖配置可解析");
    let hooks = &runtime.settings.hooks;
    assert!(!hooks.enabled);
    assert!(!hooks.parallel_listeners);
    assert_eq!(hooks.max_background_tasks, 4);
    assert_eq!(hooks.max_context_chars, 2048);
    assert_eq!(hooks.listener_timeout_ms, 2500);
    assert_eq!(hooks.listener_failure_mode.as_str(), "block");
    assert_eq!(hooks.stop_feedback_max_chars, 800);
    assert_eq!(hooks.request_finish_max_retries, 3);
    assert_eq!(hooks.commands.len(), 1);
    assert_eq!(hooks.commands[0].id, "audit");
    assert_eq!(hooks.commands[0].mode.as_str(), "background");
}

#[tokio::test]
async fn hook_config_rejects_invalid_failure_mode_and_timeout() {
    let repositories = common::in_memory_repositories().await;
    let config = service(&repositories);
    let invalid_mode = set_value(&config, KEY_HOOKS_LISTENER_FAILURE_MODE, json!("ignore")).await;
    assert!(invalid_mode.is_err(), "非法失败策略必须被配置校验拒绝");
    let invalid_timeout = set_value(&config, KEY_HOOKS_LISTENER_TIMEOUT_MS, json!(0)).await;
    assert!(invalid_timeout.is_err(), "0ms 监听器超时必须被拒绝");
    let invalid_background = set_value(&config, KEY_HOOKS_MAX_BACKGROUND_TASKS, json!(257)).await;
    assert!(invalid_background.is_err(), "后台任务上限越界必须被拒绝");
    let invalid_retry = set_value(&config, KEY_HOOKS_REQUEST_FINISH_MAX_RETRIES, json!(6)).await;
    assert!(
        invalid_retry.is_err(),
        "RequestFinish 重试上限越界必须被拒绝"
    );
    set_value(&config, KEY_HOOKS_COMMANDS, json!({"id": "legacy"}))
        .await
        .expect("config_center 的 json 类型允许写入任意 JSON，运行时解析负责拒绝");
    let error = RuntimeConfig::resolve(&config, &EffectiveScope::default())
        .await
        .expect_err("非数组命令 Hook 必须在运行时解析阶段拒绝");
    assert!(error.to_string().contains(KEY_HOOKS_COMMANDS), "{error}");
}
