//! 验证执行环境注册表、配置解析、fail-closed 沙箱与真实命令执行。

use std::path::PathBuf;
use std::sync::Arc;

use oc_core::config_system::{
    ConfigDefinition, ConfigFuture, ConfigResolver, ConfigValueType, EffectiveScope,
    KEY_EXECUTION_ENVIRONMENT, ResolvedConfig,
};
use oc_core::harness::{
    CancelToken, ExecutionCapabilities, ExecutionEnvironment, ExecutionEnvironmentError,
    ExecutionEnvironmentKind, ExecutionEnvironmentRegistry, ExecutionEnvironmentResolver,
    ExecutionFuture, ExecutionHandle, ExecutionMode, ExecutionRequest, NativeExecutionEnvironment,
    PreparedExecution,
};
use serde_json::json;
use tokio::sync::watch;

struct StaticResolver(String);

impl ConfigResolver for StaticResolver {
    fn resolve(
        &self,
        _config_key: &str,
        _scope: &EffectiveScope,
    ) -> ConfigFuture<'_, Result<ResolvedConfig, oc_core::config_system::ConfigError>> {
        let value = self.0.clone();
        Box::pin(async move {
            Ok(ResolvedConfig {
                definition: ConfigDefinition {
                    config_key: KEY_EXECUTION_ENVIRONMENT.to_owned(),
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
}

fn native_request() -> ExecutionRequest {
    ExecutionRequest {
        program: "rustc".to_owned(),
        args: vec!["--version".to_owned()],
        cwd: std::env::current_dir().expect("当前目录"),
        timeout_ms: 5_000,
        mode: ExecutionMode::Pipe,
        max_output_bytes: oc_core::harness::DEFAULT_PTY_CAPTURE_BYTES,
    }
}

#[tokio::test]
async fn resolver_defaults_native_and_fails_closed_for_unavailable_sandbox() {
    let registry = Arc::new(ExecutionEnvironmentRegistry::builtin());
    let native_resolver = ExecutionEnvironmentResolver::new(
        Arc::clone(&registry),
        Arc::new(StaticResolver("native".to_owned())),
    );
    let native = native_resolver
        .resolve(&EffectiveScope::default())
        .await
        .expect("默认 native 可用");
    assert_eq!(native.kind(), ExecutionEnvironmentKind::Native);

    let sandbox_resolver = ExecutionEnvironmentResolver::new(
        Arc::clone(&registry),
        Arc::new(StaticResolver("sandboxed".to_owned())),
    );
    match sandbox_resolver.resolve(&EffectiveScope::default()).await {
        Ok(_) => panic!("未实现的 sandboxed 必须 fail closed"),
        Err(error) => assert!(matches!(error, ExecutionEnvironmentError::Unavailable(_))),
    }

    let mut registry_with_sandbox = ExecutionEnvironmentRegistry::builtin();
    registry_with_sandbox.insert(Arc::new(AvailableSandbox));
    let resolver = ExecutionEnvironmentResolver::new(
        Arc::new(registry_with_sandbox),
        Arc::new(StaticResolver("sandboxed".to_owned())),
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
        timeout_ms: 1_000,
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
