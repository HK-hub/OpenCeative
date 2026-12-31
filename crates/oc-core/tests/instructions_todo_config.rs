//! Instructions/Todo 配置中心测试：种子、默认值、覆盖与范围校验。

mod common;

use std::sync::Arc;

use oc_core::config_system::{
    ConfigFilter, ConfigService, ConfigWrite, DefaultConfigValidator, EffectiveScope,
    KEY_INSTRUCTIONS_MAX_CACHED_WORKSPACES, KEY_INSTRUCTIONS_MAX_DIRS,
    KEY_INSTRUCTIONS_MAX_FILE_BYTES, KEY_INSTRUCTIONS_MAX_TOTAL_BYTES,
    KEY_INSTRUCTIONS_MAX_TRACKED_DIRS, KEY_TODO_MAX_ACTIVE_FORM_CHARS, KEY_TODO_MAX_CONTENT_CHARS,
    KEY_TODO_MAX_ITEMS,
};
use oc_core::harness::HarnessSettings;
use oc_core::harness::context::{
    FileProjectInstructionsLoader, InstructionSettings, ProjectInstructionsLoader,
};
use oc_core::harness::todo::TodoSettings;
use oc_core::harness::tools::TodoWriteTool;
use oc_core::harness::{NativeExecutionEnvironment, Tool, ToolContext, ToolError};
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
async fn instruction_and_todo_seeds_resolve_defaults() {
    let repositories = common::in_memory_repositories().await;
    let config = service(&repositories);
    let instructions = config
        .list_definitions(ConfigFilter {
            category: Some("instructions".to_owned()),
            tag: None,
        })
        .await
        .expect("查询 instructions 配置");
    assert_eq!(instructions.len(), 5);
    let todo = config
        .list_definitions(ConfigFilter {
            category: Some("todo".to_owned()),
            tag: None,
        })
        .await
        .expect("查询 todo 配置");
    assert_eq!(todo.len(), 3);
    let runtime = RuntimeConfig::resolve(&config, &EffectiveScope::default())
        .await
        .expect("默认配置可解析");
    assert_eq!(runtime.settings, HarnessSettings::default());
    assert_eq!(runtime.settings.instructions.max_dirs, 8);
    assert_eq!(runtime.settings.instructions.max_file_bytes, 65_536);
    assert_eq!(runtime.settings.instructions.max_total_bytes, 131_072);
    assert_eq!(runtime.settings.instructions.max_cached_workspaces, 16);
    assert_eq!(runtime.settings.instructions.max_tracked_dirs, 16);
    assert_eq!(runtime.settings.todo.max_items, 100);
    assert_eq!(runtime.settings.todo.max_content_chars, 500);
    assert_eq!(runtime.settings.todo.max_active_form_chars, 200);
}

#[tokio::test]
async fn instruction_and_todo_overrides_resolve_and_invalid_values_fail() {
    let repositories = common::in_memory_repositories().await;
    let config = service(&repositories);
    for (key, value) in [
        (KEY_INSTRUCTIONS_MAX_DIRS, json!(12)),
        (KEY_INSTRUCTIONS_MAX_FILE_BYTES, json!(32_768)),
        (KEY_INSTRUCTIONS_MAX_TOTAL_BYTES, json!(65_536)),
        (KEY_INSTRUCTIONS_MAX_CACHED_WORKSPACES, json!(4)),
        (KEY_INSTRUCTIONS_MAX_TRACKED_DIRS, json!(6)),
        (KEY_TODO_MAX_ITEMS, json!(20)),
        (KEY_TODO_MAX_CONTENT_CHARS, json!(300)),
        (KEY_TODO_MAX_ACTIVE_FORM_CHARS, json!(120)),
    ] {
        set_value(&config, key, value)
            .await
            .unwrap_or_else(|error| panic!("写入 {key} 失败：{error}"));
    }
    let runtime = RuntimeConfig::resolve(&config, &EffectiveScope::default())
        .await
        .expect("覆盖配置可解析");
    assert_eq!(runtime.settings.instructions.max_dirs, 12);
    assert_eq!(runtime.settings.instructions.max_file_bytes, 32_768);
    assert_eq!(runtime.settings.instructions.max_total_bytes, 65_536);
    assert_eq!(runtime.settings.instructions.max_cached_workspaces, 4);
    assert_eq!(runtime.settings.instructions.max_tracked_dirs, 6);
    assert_eq!(runtime.settings.todo.max_items, 20);
    assert_eq!(runtime.settings.todo.max_content_chars, 300);
    assert_eq!(runtime.settings.todo.max_active_form_chars, 120);

    assert!(
        set_value(&config, KEY_INSTRUCTIONS_MAX_DIRS, json!(65))
            .await
            .is_err()
    );
    assert!(
        set_value(&config, KEY_TODO_MAX_ITEMS, json!(1001))
            .await
            .is_err()
    );
}

#[test]
fn instruction_loader_reads_configured_limits() {
    let root = common::temp_root("oc-instruction-config");
    let workspace = root.join("workspace");
    std::fs::create_dir_all(&workspace).expect("创建工作区");
    std::fs::write(workspace.join("AGENTS.md"), "a".repeat(4096)).expect("写入指令");
    let settings = HarnessSettings {
        instructions: InstructionSettings {
            max_file_bytes: 1_024,
            max_total_bytes: 2_048,
            ..InstructionSettings::default()
        },
        ..HarnessSettings::default()
    };
    let loader =
        FileProjectInstructionsLoader::with_user_dir(None).with_settings(Arc::new(settings));
    let loaded = loader.load(&workspace);
    assert_eq!(loaded.documents.len(), 1);
    assert!(loaded.documents[0].truncated);
    assert!(loaded.documents[0].content.len() <= 1_024 + "...[内容已截断]".len());
}

#[tokio::test]
async fn todo_tool_enforces_configured_item_limit() {
    let root = common::temp_root("oc-todo-config-tool");
    let (repositories, session_id) = common::setup_session(&root).await;
    let settings = Arc::new(HarnessSettings {
        todo: TodoSettings {
            max_items: 2,
            ..TodoSettings::default()
        },
        ..HarnessSettings::default()
    });
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let context = ToolContext::new(
        root.join("project"),
        settings,
        cancel_rx,
        Arc::new(NativeExecutionEnvironment),
    )
    .expect("构造工具上下文")
    .with_session_id(session_id);
    let tool = TodoWriteTool::new(repositories.todos.clone());
    let error = tool
        .execute(
            &context,
            json!({"items": [
                {"content": "a", "status": "pending"},
                {"content": "b", "status": "pending"},
                {"content": "c", "status": "pending"}
            ]}),
        )
        .await
        .expect_err("超过配置条数必须拒绝");
    assert!(matches!(error, ToolError::InvalidArguments(_)));
    let ok = tool
        .execute(
            &context,
            json!({"items": [
                {"content": "a", "status": "pending"},
                {"content": "b", "status": "pending"}
            ]}),
        )
        .await
        .expect("配置范围内应成功");
    assert!(!ok.is_error);
}
