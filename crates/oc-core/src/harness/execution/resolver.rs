//! 执行环境注册表与基于数据库配置的解析器。
//!
//! 解析顺序：先读 `execution.environment`；`native` 直接返回真实环境；
//! `sandboxed` 时优先使用注册表中显式注入且可用的实现，否则按
//! `execution.sandbox.*` 配置构建沙箱环境；任何一步失败都 fail closed。

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use crate::config_system::{
    ConfigResolver, EffectiveScope, KEY_EXECUTION_ENVIRONMENT, KEY_EXECUTION_SANDBOX_BACKEND,
    KEY_EXECUTION_SANDBOX_CONTAINER_IMAGE, KEY_EXECUTION_SANDBOX_CONTAINER_RUNTIME,
    KEY_EXECUTION_SANDBOX_EXTRA_WRITABLE_PATHS, KEY_EXECUTION_SANDBOX_FILESYSTEM,
    KEY_EXECUTION_SANDBOX_HELPER_PATH, KEY_EXECUTION_SANDBOX_MICROVM_EGRESS_ALLOW,
    KEY_EXECUTION_SANDBOX_MICROVM_EGRESS_PROXY, KEY_EXECUTION_SANDBOX_MICROVM_GUEST_AGENT_PATH,
    KEY_EXECUTION_SANDBOX_NETWORK,
};
use crate::runtime_config::readers::{optional_string, string_list_value, string_value};

use super::environment::ExecutionEnvironment;
use super::native::NativeExecutionEnvironment;
use super::sandbox::{
    SandboxBackendId, SandboxFilesystem, SandboxNetwork, SandboxPolicy, SandboxRegistry,
};
use super::sandboxed::SandboxedExecutionEnvironment;
use super::types::{ExecutionEnvironmentError, ExecutionEnvironmentKind, ExecutionFuture};

/// 执行环境注册表；默认包含真实环境与沙箱环境两种实现。
#[derive(Clone, Default)]
pub struct ExecutionEnvironmentRegistry {
    environments: BTreeMap<ExecutionEnvironmentKind, Arc<dyn ExecutionEnvironment>>,
}

impl ExecutionEnvironmentRegistry {
    /// 创建内置注册表：真实环境 + 未配置后端的沙箱占位。
    pub fn builtin() -> Self {
        let mut registry = Self::default();
        registry.insert(Arc::new(NativeExecutionEnvironment));
        registry.insert(Arc::new(SandboxedExecutionEnvironment::default()));
        registry
    }

    /// 注册或替换执行环境实现。
    pub fn insert(&mut self, environment: Arc<dyn ExecutionEnvironment>) {
        self.environments.insert(environment.kind(), environment);
    }

    /// 按种类获取执行环境。
    pub fn get(&self, kind: ExecutionEnvironmentKind) -> Option<Arc<dyn ExecutionEnvironment>> {
        self.environments.get(&kind).cloned()
    }
}

/// 基于数据库配置解析执行环境。
pub struct ExecutionEnvironmentResolver {
    registry: Arc<ExecutionEnvironmentRegistry>,
    sandbox: Arc<SandboxRegistry>,
    config: Arc<dyn ConfigResolver>,
}

impl ExecutionEnvironmentResolver {
    /// 创建执行环境解析器；沙箱后端默认为内置 CLI 后端集合。
    pub fn new(
        registry: Arc<ExecutionEnvironmentRegistry>,
        config: Arc<dyn ConfigResolver>,
    ) -> Self {
        Self {
            registry,
            sandbox: Arc::new(SandboxRegistry::builtin()),
            config,
        }
    }

    /// 替换沙箱后端注册表（测试替身或平台定制）。
    pub fn with_sandbox_registry(mut self, sandbox: Arc<SandboxRegistry>) -> Self {
        self.sandbox = sandbox;
        self
    }

    /// 按有效作用域解析执行环境并检查其可用性。
    pub fn resolve(
        &self,
        scope: &EffectiveScope,
    ) -> ExecutionFuture<'_, Result<Arc<dyn ExecutionEnvironment>, ExecutionEnvironmentError>> {
        let registry = Arc::clone(&self.registry);
        let sandbox = Arc::clone(&self.sandbox);
        let config = Arc::clone(&self.config);
        let scope = scope.clone();
        Box::pin(async move {
            let kind = resolve_kind(config.as_ref(), &scope).await?;
            if kind == ExecutionEnvironmentKind::Sandboxed {
                if let Some(environment) = registry.get(kind)
                    && environment.check_available().is_ok()
                {
                    return Ok(environment);
                }
                let environment =
                    build_sandboxed(sandbox.as_ref(), config.as_ref(), &scope).await?;
                environment.check_available()?;
                return Ok(Arc::new(environment));
            }
            let environment = registry.get(kind).ok_or_else(|| {
                ExecutionEnvironmentError::UnknownEnvironment(kind.as_str().to_owned())
            })?;
            environment.check_available()?;
            Ok(environment)
        })
    }
}

async fn resolve_kind(
    config: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<ExecutionEnvironmentKind, ExecutionEnvironmentError> {
    let resolved = config
        .resolve(KEY_EXECUTION_ENVIRONMENT, scope)
        .await
        .map_err(unavailable)?;
    let raw = resolved
        .value
        .as_str()
        .ok_or_else(|| ExecutionEnvironmentError::UnknownEnvironment(resolved.value.to_string()))?;
    ExecutionEnvironmentKind::parse(raw)
        .ok_or_else(|| ExecutionEnvironmentError::UnknownEnvironment(raw.to_owned()))
}

async fn build_sandboxed(
    registry: &SandboxRegistry,
    config: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<SandboxedExecutionEnvironment, ExecutionEnvironmentError> {
    let backend_raw = string_value(config, KEY_EXECUTION_SANDBOX_BACKEND, scope)
        .await
        .map_err(unavailable)?;
    let requested = SandboxBackendId::parse(&backend_raw)
        .ok_or_else(|| ExecutionEnvironmentError::UnknownEnvironment(backend_raw.clone()))?;
    let policy = build_policy(config, scope).await?;
    let backend = registry.select(requested)?;
    SandboxedExecutionEnvironment::new(backend, policy)
}

async fn build_policy(
    config: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<SandboxPolicy, ExecutionEnvironmentError> {
    let filesystem = parse_filesystem(config, scope).await?;
    let network = parse_network(config, scope).await?;
    let extra_writable_paths =
        string_list_value(config, KEY_EXECUTION_SANDBOX_EXTRA_WRITABLE_PATHS, scope)
            .await
            .map_err(unavailable)?
            .into_iter()
            .map(PathBuf::from)
            .collect();
    let container_image = non_empty(
        optional_string(config, KEY_EXECUTION_SANDBOX_CONTAINER_IMAGE, scope)
            .await
            .map_err(unavailable)?,
    );
    let container_runtime = non_empty(
        optional_string(config, KEY_EXECUTION_SANDBOX_CONTAINER_RUNTIME, scope)
            .await
            .map_err(unavailable)?,
    );
    let helper_path = non_empty(
        optional_string(config, KEY_EXECUTION_SANDBOX_HELPER_PATH, scope)
            .await
            .map_err(unavailable)?,
    )
    .map(PathBuf::from);
    let microvm_egress_allowlist =
        string_list_value(config, KEY_EXECUTION_SANDBOX_MICROVM_EGRESS_ALLOW, scope)
            .await
            .map_err(unavailable)?;
    let microvm_egress_proxy = non_empty(
        optional_string(config, KEY_EXECUTION_SANDBOX_MICROVM_EGRESS_PROXY, scope)
            .await
            .map_err(unavailable)?,
    );
    let microvm_guest_agent_path = non_empty(
        optional_string(
            config,
            KEY_EXECUTION_SANDBOX_MICROVM_GUEST_AGENT_PATH,
            scope,
        )
        .await
        .map_err(unavailable)?,
    )
    .map(PathBuf::from);
    let policy = SandboxPolicy {
        filesystem,
        network,
        extra_writable_paths,
        container_image,
        container_runtime,
        helper_path,
        microvm_egress_allowlist,
        microvm_egress_proxy,
        microvm_guest_agent_path,
    };
    policy.validate()?;
    Ok(policy)
}

async fn parse_filesystem(
    config: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<SandboxFilesystem, ExecutionEnvironmentError> {
    let raw = string_value(config, KEY_EXECUTION_SANDBOX_FILESYSTEM, scope)
        .await
        .map_err(unavailable)?;
    SandboxFilesystem::parse(&raw)
        .ok_or_else(|| ExecutionEnvironmentError::UnknownEnvironment(raw.clone()))
}

async fn parse_network(
    config: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<SandboxNetwork, ExecutionEnvironmentError> {
    let raw = string_value(config, KEY_EXECUTION_SANDBOX_NETWORK, scope)
        .await
        .map_err(unavailable)?;
    SandboxNetwork::parse(&raw)
        .ok_or_else(|| ExecutionEnvironmentError::UnknownEnvironment(raw.clone()))
}

fn unavailable(error: impl std::fmt::Display) -> ExecutionEnvironmentError {
    ExecutionEnvironmentError::Unavailable(error.to_string())
}

fn non_empty(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.trim().is_empty())
}
