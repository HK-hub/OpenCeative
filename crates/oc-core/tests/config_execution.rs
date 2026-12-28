//! 执行环境配置解析测试：默认真实环境、陌生配置 fail-closed 与可用沙箱路由。

mod common;

use std::sync::Arc;

use common::config_support::{SEED_EXECUTION_ENVIRONMENT, TEST_ACTOR, service_for, write};
use common::in_memory_repositories;
use oc_core::harness::{
    CancelToken, ExecutionCapabilities, ExecutionEnvironment, ExecutionEnvironmentError,
    ExecutionEnvironmentKind, ExecutionEnvironmentRegistry, ExecutionEnvironmentResolver,
    ExecutionFuture, ExecutionHandle, ExecutionRequest, PreparedExecution, StreamingProcess,
};
use oc_core::{ConfigResolver, ConfigScopeType, ConfigWrite, EffectiveScope, ResolvedConfig};
use serde_json::json;

/// 可用的假沙箱实现，仅用于验证解析器在注册可用后端后的路由结果。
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
        Box::pin(async {
            Err(ExecutionEnvironmentError::Unavailable(
                "测试替身".to_owned(),
            ))
        })
    }

    fn spawn_streaming(
        &self,
        _prepared: PreparedExecution,
    ) -> ExecutionFuture<'_, Result<StreamingProcess, ExecutionEnvironmentError>> {
        Box::pin(async {
            Err(ExecutionEnvironmentError::Unavailable(
                "测试替身".to_owned(),
            ))
        })
    }
}

#[tokio::test]
async fn execution_environment_resolver_reads_database_config() {
    let repositories = in_memory_repositories().await;
    let service = Arc::new(service_for(&repositories));

    let registry = Arc::new(ExecutionEnvironmentRegistry::builtin());
    let resolver = ExecutionEnvironmentResolver::new(
        Arc::clone(&registry),
        Arc::clone(&service) as Arc<dyn ConfigResolver>,
    )
    .with_sandbox_registry(Arc::new(oc_core::harness::SandboxRegistry::empty()));
    let default_environment = resolver
        .resolve(&EffectiveScope::default())
        .await
        .expect("默认解析真实环境");
    assert_eq!(default_environment.kind(), ExecutionEnvironmentKind::Native);

    service
        .set(write(
            SEED_EXECUTION_ENVIRONMENT,
            ConfigScopeType::User,
            "",
            json!("sandboxed"),
        ))
        .await
        .expect("写入 sandboxed");
    match resolver.resolve(&EffectiveScope::default()).await {
        Ok(environment) => panic!(
            "未实现的沙箱必须 fail closed，实际解析为 {:?}",
            environment.kind()
        ),
        Err(error) => assert!(matches!(error, ExecutionEnvironmentError::Unavailable(_))),
    }

    let mut registry_with_sandbox = ExecutionEnvironmentRegistry::builtin();
    registry_with_sandbox.insert(Arc::new(AvailableSandbox));
    let resolver_with_sandbox = ExecutionEnvironmentResolver::new(
        Arc::new(registry_with_sandbox),
        Arc::clone(&service) as Arc<dyn ConfigResolver>,
    );
    let sandboxed = resolver_with_sandbox
        .resolve(&EffectiveScope::default())
        .await
        .expect("注册可用沙箱后可解析");
    assert_eq!(sandboxed.kind(), ExecutionEnvironmentKind::Sandboxed);
    assert!(sandboxed.capabilities().available);

    repositories
        .configs
        .set_value(ConfigWrite {
            config_key: SEED_EXECUTION_ENVIRONMENT.to_owned(),
            scope_type: ConfigScopeType::Project,
            scope_id: "p-corrupt".to_owned(),
            value: json!("unknown-runtime"),
            expected_version: None,
            actor: TEST_ACTOR.to_owned(),
            reason: Some("绕过校验器模拟损坏数据".to_owned()),
        })
        .await
        .expect("底层存储允许写入损坏值");
    match resolver_with_sandbox
        .resolve(&EffectiveScope {
            project_id: Some("p-corrupt".to_owned()),
            ..EffectiveScope::default()
        })
        .await
    {
        Ok(environment) => panic!(
            "损坏配置值必须显式报错，实际解析为 {:?}",
            environment.kind()
        ),
        Err(error) => assert!(matches!(
            error,
            ExecutionEnvironmentError::UnknownEnvironment(_)
        )),
    }
}

#[tokio::test]
async fn config_resolver_trait_object_returns_typed_snapshot() {
    let repositories = in_memory_repositories().await;
    let service = service_for(&repositories);
    let resolver: Arc<dyn ConfigResolver> = Arc::new(service);
    let resolved: ResolvedConfig = resolver
        .resolve(SEED_EXECUTION_ENVIRONMENT, &EffectiveScope::default())
        .await
        .expect("通过 trait object 解析");
    assert_eq!(resolved.definition.config_key, SEED_EXECUTION_ENVIRONMENT);
    assert_eq!(resolved.value, json!("native"));
    assert_eq!(resolved.source_version, None);
}
