//! 验证执行环境注册表、配置解析、fail-closed 沙箱与真实命令执行。

mod common;

use std::path::PathBuf;
use std::sync::Arc;

use common::config_support::service_for;
use oc_core::config_system::{
    ConfigDefinition, ConfigFilter, ConfigFuture, ConfigResolver, ConfigValueType, EffectiveScope,
    KEY_EXECUTION_ENVIRONMENT, KEY_EXECUTION_SANDBOX_BACKEND, KEY_EXECUTION_SANDBOX_NETWORK,
    ResolvedConfig,
};
use oc_core::harness::{
    CancelToken, ExecutionCapabilities, ExecutionEnvironment, ExecutionEnvironmentError,
    ExecutionEnvironmentKind, ExecutionEnvironmentRegistry, ExecutionEnvironmentResolver,
    ExecutionFuture, ExecutionHandle, ExecutionMode, ExecutionRequest, NativeExecutionEnvironment,
    PreparedExecution, SandboxRegistry, StreamingProcess,
};
use serde_json::json;
use tokio::sync::watch;

#[tokio::test]
async fn sandbox_config_seeds_cover_backend_policy_and_grants() {
    let repositories = oc_core::SqliteDatabase::open_in_memory()
        .await
        .expect("打开内存库")
        .repositories();
    let definitions = service_for(&repositories)
        .list_definitions(ConfigFilter {
            category: Some("execution".to_owned()),
            tag: None,
        })
        .await
        .expect("查询执行环境配置");
    assert_eq!(
        definitions.len(),
        11,
        "执行环境应有 11 条配置种子（含 microVM 出口白名单、代理与 guest agent 资产）"
    );
    let backend = definitions
        .iter()
        .find(|definition| definition.config_key == KEY_EXECUTION_SANDBOX_BACKEND)
        .expect("存在沙箱后端配置");
    assert_eq!(backend.default_value, json!("auto"));
    let network = definitions
        .iter()
        .find(|definition| definition.config_key == KEY_EXECUTION_SANDBOX_NETWORK)
        .expect("存在沙箱网络配置");
    assert_eq!(network.default_value, json!("deny"));
}

struct StaticResolver {
    environment: String,
}

const SANDBOX_DEFAULTS: [(&str, &str); 3] = [
    ("execution.sandbox.backend", "\"auto\""),
    ("execution.sandbox.filesystem", "\"workspace_write\""),
    ("execution.sandbox.network", "\"deny\""),
];

impl ConfigResolver for StaticResolver {
    fn resolve(
        &self,
        config_key: &str,
        _scope: &EffectiveScope,
    ) -> ConfigFuture<'_, Result<ResolvedConfig, oc_core::config_system::ConfigError>> {
        let key = config_key.to_owned();
        let value = if config_key == KEY_EXECUTION_ENVIRONMENT {
            json!(self.environment.clone())
        } else if let Some((_, literal)) = SANDBOX_DEFAULTS
            .iter()
            .find(|(name, _)| *name == config_key)
        {
            serde_json::from_str(literal).expect("测试字面量合法")
        } else if config_key == "execution.sandbox.extra_writable_paths" {
            json!([])
        } else {
            json!("")
        };
        Box::pin(async move {
            Ok(ResolvedConfig {
                definition: ConfigDefinition {
                    config_key: key,
                    category: "execution".to_owned(),
                    tags: vec![],
                    value_type: ConfigValueType::Enum,
                    default_value: json!("native"),
                    description: "test".to_owned(),
                    constraints: json!({"allowed_values": ["native", "sandboxed"]}),
                    is_secret_ref: false,
                    is_editable: true,
                    created_at_ms: 0,
                    updated_at_ms: 0,
                },
                value: json!(value),
                source_scope_type: None,
                source_scope_id: None,
                source_version: None,
            })
        })
    }
}

struct AvailableSandbox;

impl ExecutionEnvironment for AvailableSandbox {
    fn kind(&self) -> ExecutionEnvironmentKind {
        ExecutionEnvironmentKind::Sandboxed
    }

    fn capabilities(&self) -> ExecutionCapabilities {
        ExecutionCapabilities {
            kind: ExecutionEnvironmentKind::Sandboxed,
            available: true,
            process_isolation: true,
            filesystem_isolation: true,
            network_isolation: true,
            pty_supported: false,
        }
    }

    fn check_available(&self) -> Result<(), ExecutionEnvironmentError> {
        Ok(())
    }

    fn prepare(
        &self,
        request: ExecutionRequest,
    ) -> Result<PreparedExecution, ExecutionEnvironmentError> {
        Ok(PreparedExecution { request })
    }

    fn spawn(
        &self,
        _prepared: PreparedExecution,
        _cancel: CancelToken,
    ) -> ExecutionFuture<'_, Result<ExecutionHandle, ExecutionEnvironmentError>> {
        Box::pin(async { Err(ExecutionEnvironmentError::Unavailable("test".to_owned())) })
    }

    fn spawn_streaming(
        &self,
        _prepared: PreparedExecution,
    ) -> ExecutionFuture<'_, Result<StreamingProcess, ExecutionEnvironmentError>> {
        Box::pin(async { Err(ExecutionEnvironmentError::Unavailable("test".to_owned())) })
    }
}

fn native_request() -> ExecutionRequest {
    ExecutionRequest {
        program: "rustc".to_owned(),
        args: vec!["--version".to_owned()],
        cwd: std::env::current_dir().expect("当前目录"),
        timeout_ms: Some(5_000),
        mode: ExecutionMode::Pipe,
        max_output_bytes: oc_core::harness::DEFAULT_PTY_CAPTURE_BYTES,
    }
}

#[tokio::test]
async fn resolver_defaults_native_and_fails_closed_for_unavailable_sandbox() {
    let registry = Arc::new(ExecutionEnvironmentRegistry::builtin());
    let native_resolver = ExecutionEnvironmentResolver::new(
        Arc::clone(&registry),
        Arc::new(StaticResolver {
            environment: "native".to_owned(),
        }),
    );
    let native = native_resolver
        .resolve(&EffectiveScope::default())
        .await
        .expect("默认 native 可用");
    assert_eq!(native.kind(), ExecutionEnvironmentKind::Native);

    let sandbox_resolver = ExecutionEnvironmentResolver::new(
        Arc::clone(&registry),
        Arc::new(StaticResolver {
            environment: "sandboxed".to_owned(),
        }),
    )
    .with_sandbox_registry(Arc::new(SandboxRegistry::empty()));
    match sandbox_resolver.resolve(&EffectiveScope::default()).await {
        Ok(_) => panic!("未实现的 sandboxed 必须 fail closed"),
        Err(error) => assert!(matches!(error, ExecutionEnvironmentError::Unavailable(_))),
    }

    let mut registry_with_sandbox = ExecutionEnvironmentRegistry::builtin();
    registry_with_sandbox.insert(Arc::new(AvailableSandbox));
    let resolver = ExecutionEnvironmentResolver::new(
        Arc::new(registry_with_sandbox),
        Arc::new(StaticResolver {
            environment: "sandboxed".to_owned(),
        }),
    );
    let sandboxed = resolver
        .resolve(&EffectiveScope::default())
        .await
        .expect("可用 sandboxed 可解析");
    assert_eq!(sandboxed.kind(), ExecutionEnvironmentKind::Sandboxed);
}

#[tokio::test]
async fn native_environment_executes_command() {
    let environment = NativeExecutionEnvironment;
    environment.check_available().expect("native 可用");
    let prepared = environment.prepare(native_request()).expect("准备命令");
    let (_cancel_tx, cancel_rx) = watch::channel(false);
    let handle = environment
        .spawn(prepared, cancel_rx.clone())
        .await
        .expect("启动命令");
    let output = handle.wait(cancel_rx).await.expect("命令结束");
    assert!(output.success);
    assert!(output.stdout.contains("rustc"));
}

#[tokio::test]
async fn binary_missing_is_reported_as_io_error() {
    let environment = NativeExecutionEnvironment;
    let result = environment.prepare(ExecutionRequest {
        program: "definitely-not-a-real-program".to_owned(),
        args: vec![],
        cwd: PathBuf::from("."),
        timeout_ms: Some(1_000),
        mode: ExecutionMode::Pipe,
        max_output_bytes: oc_core::harness::DEFAULT_PTY_CAPTURE_BYTES,
    });
    let prepared = result.expect("准备只校验路径，不检查可执行文件存在");
    let (_cancel_tx, cancel_rx) = watch::channel(false);
    match environment.spawn(prepared, cancel_rx).await {
        Ok(_) => panic!("不存在的程序应返回 I/O 错误"),
        Err(error) => assert!(matches!(error, ExecutionEnvironmentError::Io(_))),
    }
}
