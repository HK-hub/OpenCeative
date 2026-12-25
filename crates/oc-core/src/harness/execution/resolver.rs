//! 执行环境注册表与基于数据库配置的解析器。

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::config_system::{ConfigResolver, EffectiveScope, KEY_EXECUTION_ENVIRONMENT};

use super::environment::ExecutionEnvironment;
use super::native::NativeExecutionEnvironment;
use super::sandboxed::SandboxedExecutionEnvironment;
use super::types::{ExecutionEnvironmentError, ExecutionEnvironmentKind, ExecutionFuture};

/// 执行环境注册表；默认包含真实环境与沙箱环境两种实现。
#[derive(Clone, Default)]
pub struct ExecutionEnvironmentRegistry {
    environments: BTreeMap<ExecutionEnvironmentKind, Arc<dyn ExecutionEnvironment>>,
}

impl ExecutionEnvironmentRegistry {
    /// 创建仅含默认真实环境的注册表（并注册不可用的沙箱占位）。
    pub fn builtin() -> Self {
        let mut registry = Self::default();
        registry.insert(Arc::new(NativeExecutionEnvironment));
        registry.insert(Arc::new(SandboxedExecutionEnvironment));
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

/// 基于数据库配置解析执行环境；解决“真实环境默认、沙箱不可用 fail closed”。
pub struct ExecutionEnvironmentResolver {
    registry: Arc<ExecutionEnvironmentRegistry>,
    config: Arc<dyn ConfigResolver>,
}

impl ExecutionEnvironmentResolver {
    /// 创建执行环境解析器。
    pub fn new(
        registry: Arc<ExecutionEnvironmentRegistry>,
        config: Arc<dyn ConfigResolver>,
    ) -> Self {
        Self { registry, config }
    }

    /// 按有效作用域解析执行环境并检查其可用性。
    pub fn resolve(
        &self,
        scope: &EffectiveScope,
    ) -> ExecutionFuture<'_, Result<Arc<dyn ExecutionEnvironment>, ExecutionEnvironmentError>> {
        let registry = Arc::clone(&self.registry);
        let config = Arc::clone(&self.config);
        let scope = scope.clone();
        Box::pin(async move {
            let resolved = config
                .resolve(KEY_EXECUTION_ENVIRONMENT, &scope)
                .await
                .map_err(|error| ExecutionEnvironmentError::Unavailable(error.to_string()))?;
            let raw = resolved.value.as_str().ok_or_else(|| {
                ExecutionEnvironmentError::UnknownEnvironment(resolved.value.to_string())
            })?;
            let kind = ExecutionEnvironmentKind::parse(raw)
                .ok_or_else(|| ExecutionEnvironmentError::UnknownEnvironment(raw.to_owned()))?;
            let environment = registry
                .get(kind)
                .ok_or_else(|| ExecutionEnvironmentError::UnknownEnvironment(raw.to_owned()))?;
            environment.check_available()?;
            Ok(environment)
        })
    }
}
