//! 终端 shell 配置、平台解析与 `run_command` command 模式端到端契约测试。

mod common;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use common::config_support::service_for;
use common::{in_memory_repositories, temp_root};
use oc_core::RuntimeConfig;
use oc_core::config_system::{
    ConfigError, ConfigFilter, ConfigScopeType, ConfigValueType, ConfigWrite,
    KEY_TOOLS_COMMAND_PTY_MAX_CAPTURE_BYTES, KEY_TOOLS_COMMAND_SHELL, KEY_TOOLS_COMMAND_SHELL_PATH,
};
use oc_core::harness::JsonSchemaValidator;
use oc_core::harness::settings::{HarnessSettings, HarnessSettingsError};
use oc_core::harness::{
    DEFAULT_PTY_CAPTURE_BYTES, InMemoryToolRegistry, NativeExecutionEnvironment, ResolvedShell,
    ShellFlavor, ShellResolver, TerminalShell, TerminalShellError, ToolContext, ToolError,
    ToolRegistry, ToolSchemaValidator,
};
use oc_core::{EffectiveScope, RuntimeConfigError};
use serde_json::{Value, json};
use tokio::sync::watch;

const TEST_ACTOR: &str = "terminal-shell-test";

fn write(key: &str, value: Value) -> ConfigWrite {
    ConfigWrite {
        config_key: key.to_owned(),
        scope_type: ConfigScopeType::User,
        scope_id: String::new(),
        value,
        expected_version: None,
        actor: TEST_ACTOR.to_owned(),
        reason: None,
    }
}

#[tokio::test]
async fn shell_config_seeds_are_typed_validated_and_resolvable() {
    let repositories = in_memory_repositories().await;
    let service = service_for(&repositories);

    let shell = service
        .get_definition(KEY_TOOLS_COMMAND_SHELL)
        .await
        .expect("shell 定义");
    assert_eq!(shell.category, "tools");
    assert_eq!(shell.value_type, ConfigValueType::Enum);
    assert_eq!(shell.default_value, json!("default"));
    assert!(shell.tags.iter().any(|tag| tag == "shell"));
    let allowed = shell
        .constraints
        .get("allowed_values")
        .and_then(Value::as_array)
        .expect("allowed_values");
    for value in ["default", "bash", "cmd", "powershell7", "powershell"] {
        assert!(allowed.contains(&json!(value)));
    }

    let path = service
        .get_definition(KEY_TOOLS_COMMAND_SHELL_PATH)
        .await
        .expect("shell path 定义");
    assert_eq!(path.value_type, ConfigValueType::Path);
    assert_eq!(path.default_value, json!(""));
    assert_eq!(
        path.constraints.get("max_length").and_then(Value::as_u64),
        Some(1_024)
    );

    let capture = service
        .get_definition(KEY_TOOLS_COMMAND_PTY_MAX_CAPTURE_BYTES)
        .await
        .expect("PTY 捕获上限定义");
    assert_eq!(capture.default_value, json!(8_388_608));
    assert_eq!(
        capture.constraints.get("min").and_then(Value::as_u64),
        Some(1_024)
    );
    assert_eq!(
        capture.constraints.get("max").and_then(Value::as_u64),
        Some(67_108_864)
    );

    let defaults = RuntimeConfig::resolve(&service, &EffectiveScope::default())
        .await
        .expect("默认配置");
    assert_eq!(defaults.settings.command_shell, TerminalShell::Default);
    assert_eq!(defaults.settings.command_shell_path, None);
    assert_eq!(
        defaults.settings.command_pty_max_capture_bytes,
        DEFAULT_PTY_CAPTURE_BYTES
    );

    service
        .set(write(KEY_TOOLS_COMMAND_SHELL, json!("powershell7")))
        .await
        .expect("写入 shell 覆盖");
    let overridden = RuntimeConfig::resolve(&service, &EffectiveScope::default())
        .await
        .expect("解析 shell 覆盖");
    assert_eq!(
        overridden.settings.command_shell,
        TerminalShell::PowerShell7
    );

    let invalid = service
        .set(write(KEY_TOOLS_COMMAND_SHELL, json!("fish")))
        .await
        .expect_err("未知 shell 必须在配置写入时拒绝");
    assert!(matches!(invalid, ConfigError::InvalidValue(_)));

    service
        .set(write(KEY_TOOLS_COMMAND_SHELL_PATH, json!("bad\npath")))
        .await
        .expect("配置层仅做类型/长度校验");
    let error = RuntimeConfig::resolve(&service, &EffectiveScope::default())
        .await
        .expect_err("控制字符路径必须在运行时解析时拒绝");
    assert!(matches!(
        error,
        RuntimeConfigError::Settings(HarnessSettingsError::InvalidCommandShellPath)
    ));

    let definitions = service
        .list_definitions(ConfigFilter {
            category: Some("tools".to_owned()),
            tag: Some("shell".to_owned()),
        })
        .await
        .expect("按标签列出 shell 配置");
    assert_eq!(definitions.len(), 2);
}

#[tokio::test]
async fn run_command_uses_configured_shell_from_config_center() {
    let repositories = in_memory_repositories().await;
    let service = service_for(&repositories);
    let shell = if cfg!(windows) { "cmd" } else { "default" };
    service
        .set(write(KEY_TOOLS_COMMAND_SHELL, json!(shell)))
        .await
        .expect("写入终端 shell");
    let runtime = RuntimeConfig::resolve(&service, &EffectiveScope::default())
        .await
        .expect("解析运行时配置");
    let output = run_pty_command(
        &runtime.settings,
        json!({
            "command": "echo CONFIG_SHELL_OK",
            "mode": "pty",
        }),
    )
    .await;
    assert!(!output.is_error, "命令应成功：{}", output.content);
    assert!(output.content.contains("CONFIG_SHELL_OK"));
}

#[tokio::test]
async fn explicit_shell_path_override_is_used_for_pty_commands() {
    let repositories = in_memory_repositories().await;
    let service = service_for(&repositories);
    let (shell, path) = host_override_shell();
    service
        .set(write(KEY_TOOLS_COMMAND_SHELL, json!(shell)))
        .await
        .expect("写入 shell 类型");
    service
        .set(write(KEY_TOOLS_COMMAND_SHELL_PATH, json!(path)))
        .await
        .expect("写入 shell 路径");
    let runtime = RuntimeConfig::resolve(&service, &EffectiveScope::default())
        .await
        .expect("解析运行时配置");
    assert_eq!(
        runtime.settings.command_shell_path.as_deref(),
        Some(path.as_str())
    );
    let output = run_pty_command(
        &runtime.settings,
        json!({"command": "echo PATH_OVERRIDE_OK", "mode": "pty"}),
    )
    .await;
    assert!(!output.is_error, "命令应成功：{}", output.content);
    assert!(output.content.contains("PATH_OVERRIDE_OK"));
}

type CapturedInvocation = Arc<Mutex<Option<(TerminalShell, Option<String>)>>>;

struct RecordingResolver {
    captured: CapturedInvocation,
    result: Result<ResolvedShell, TerminalShellError>,
}

impl ShellResolver for RecordingResolver {
    fn resolve(
        &self,
        shell: TerminalShell,
        path_override: Option<&str>,
    ) -> Result<ResolvedShell, TerminalShellError> {
        *self.captured.lock().expect("锁") = Some((shell, path_override.map(str::to_owned)));
        self.result.clone()
    }
}

#[tokio::test]
async fn tool_context_injects_shell_resolver_and_maps_resolution_errors() {
    let root = temp_root("opencreative-shell-resolver-test");
    let (program, flavor) = host_shell_binary();
    let captured = Arc::new(Mutex::new(None));
    let resolver = Arc::new(RecordingResolver {
        captured: Arc::clone(&captured),
        result: Ok(ResolvedShell::new(PathBuf::from(program), flavor, false)),
    });
    let settings = Arc::new(HarnessSettings {
        command_shell: TerminalShell::PowerShell7,
        command_shell_path: Some("custom-shell-path".to_owned()),
        ..HarnessSettings::default()
    });
    let (_tx, cancel) = watch::channel(false);
    let context = ToolContext::new(
        &root,
        settings,
        cancel,
        Arc::new(NativeExecutionEnvironment),
    )
    .expect("上下文")
    .with_shell_resolver(resolver);
    let tool = InMemoryToolRegistry::builtin_code()
        .get("run_command")
        .expect("run_command");
    let output = tool
        .execute(
            &context,
            json!({"command": "echo RESOLVER_OK", "mode": "pty"}),
        )
        .await
        .expect("命令应成功");
    assert!(!output.is_error, "{}", output.content);
    assert!(output.content.contains("RESOLVER_OK"));
    let invocation = captured.lock().expect("锁").clone().expect("已调用");
    assert_eq!(invocation.0, TerminalShell::PowerShell7);
    assert_eq!(invocation.1.as_deref(), Some("custom-shell-path"));

    let failing_context = ToolContext::new(
        &root,
        Arc::new(HarnessSettings::default()),
        watch::channel(false).1,
        Arc::new(NativeExecutionEnvironment),
    )
    .expect("上下文")
    .with_shell_resolver(Arc::new(RecordingResolver {
        captured: Arc::new(Mutex::new(None)),
        result: Err(TerminalShellError::Unsupported {
            shell: "cmd".to_owned(),
            platform: "linux".to_owned(),
        }),
    }));
    let error = tool
        .execute(&failing_context, json!({"command": "echo x"}))
        .await
        .expect_err("解析失败应返回工具错误");
    assert!(matches!(error, ToolError::ExecutionEnvironment(_)));
}

#[tokio::test]
async fn run_command_rejects_conflicting_program_and_command_inputs() {
    let root = temp_root("opencreative-shell-args-test");
    let (_tx, cancel) = watch::channel(false);
    let context = ToolContext::new(
        &root,
        Arc::new(HarnessSettings::default()),
        cancel,
        Arc::new(NativeExecutionEnvironment),
    )
    .expect("上下文");
    let tool = InMemoryToolRegistry::builtin_code()
        .get("run_command")
        .expect("run_command");
    for invalid in [
        json!({"program": "cmd", "command": "echo x"}),
        json!({"command": "echo x", "args": ["y"]}),
        json!({"command": "  "}),
        json!({}),
    ] {
        let error = tool
            .execute(&context, invalid)
            .await
            .expect_err("非法组合应拒绝");
        assert!(matches!(error, ToolError::InvalidArguments(_)));
    }
}

#[test]
fn run_command_schema_enforces_program_or_command_exclusivity() {
    let tool = InMemoryToolRegistry::builtin_code()
        .get("run_command")
        .expect("run_command");
    let schema = tool.parameters_schema();
    let validator = JsonSchemaValidator;
    assert!(
        validator
            .validate(&schema, &json!({"program": "cmd"}))
            .is_ok()
    );
    assert!(
        validator
            .validate(&schema, &json!({"command": "echo ok", "mode": "pty"}))
            .is_ok()
    );
    assert!(
        validator
            .validate(&schema, &json!({"program": "cmd", "command": "echo ok"}))
            .is_err()
    );
    assert!(validator.validate(&schema, &json!({})).is_err());
}

async fn run_pty_command(
    settings: &HarnessSettings,
    arguments: Value,
) -> oc_core::harness::ToolOutput {
    let root = temp_root("opencreative-shell-e2e-test");
    let (_tx, cancel) = watch::channel(false);
    let context = ToolContext::new(
        &root,
        Arc::new(settings.clone()),
        cancel,
        Arc::new(NativeExecutionEnvironment),
    )
    .expect("上下文");
    let tool = InMemoryToolRegistry::builtin_code()
        .get("run_command")
        .expect("run_command");
    tool.execute(&context, arguments).await.expect("工具调用")
}

#[cfg(windows)]
fn host_override_shell() -> (&'static str, String) {
    (
        "cmd",
        std::env::var("COMSPEC").unwrap_or_else(|_| r"C:\Windows\System32\cmd.exe".to_owned()),
    )
}

#[cfg(not(windows))]
fn host_override_shell() -> (&'static str, String) {
    ("default", "/bin/sh".to_owned())
}

#[cfg(windows)]
fn host_shell_binary() -> (String, ShellFlavor) {
    (
        std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".to_owned()),
        ShellFlavor::Cmd,
    )
}

#[cfg(not(windows))]
fn host_shell_binary() -> (String, ShellFlavor) {
    ("/bin/sh".to_owned(), ShellFlavor::Posix)
}
