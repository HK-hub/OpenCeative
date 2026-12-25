//! 命令/进程执行环境：真实环境（默认）与沙箱环境两种实现。
//!
//! 执行环境与策略/工具解耦：`run_command` 类工具只依赖
//! [`ExecutionEnvironment`]，由 [`ExecutionEnvironmentResolver`] 根据数据库配置
//! `execution.environment` 选择实现；沙箱不可用时 fail closed，不回退真实环境。

use std::collections::BTreeMap;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::process::Command;
use tokio::sync::watch;
use tokio::time::timeout;

use crate::config_system::{ConfigResolver, EffectiveScope, KEY_EXECUTION_ENVIRONMENT};

const KIND_NATIVE: &str = "native";
const KIND_SANDBOXED: &str = "sandboxed";
const SANDBOX_UNAVAILABLE_REASON: &str = "沙箱执行后端尚未实现";

/// 取消信号类型；后续可替换为跨服务 CancelToken 抽象。
pub type CancelToken = watch::Receiver<bool>;

/// 执行环境异步结果类型。
pub type ExecutionFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 执行环境种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionEnvironmentKind {
    /// 真实本机环境（默认）。
    Native,
    /// 受控沙箱环境。
    Sandboxed,
}

impl ExecutionEnvironmentKind {
    /// 转为配置值字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Native => KIND_NATIVE,
            Self::Sandboxed => KIND_SANDBOXED,
        }
    }

    /// 从配置值解析环境种类。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            KIND_NATIVE => Some(Self::Native),
            KIND_SANDBOXED => Some(Self::Sandboxed),
            _ => None,
        }
    }
}

/// 执行环境能力声明；调用方据此判断隔离能力与是否可用。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionCapabilities {
    /// 环境种类。
    pub kind: ExecutionEnvironmentKind,
    /// 当前环境是否可用。
    pub available: bool,
    /// 是否提供进程隔离。
    pub process_isolation: bool,
    /// 是否提供文件系统隔离。
    pub filesystem_isolation: bool,
    /// 是否提供网络隔离。
    pub network_isolation: bool,
    /// 是否支持 PTY。
    pub pty_supported: bool,
}

/// 一次执行请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionRequest {
    /// 可执行文件。
    pub program: String,
    /// 参数列表。
    pub args: Vec<String>,
    /// 工作目录。
    pub cwd: PathBuf,
    /// 超时时间（毫秒）。
    pub timeout_ms: u64,
}

/// 已校验、可执行的请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedExecution {
    /// 校验后的请求内容。
    pub request: ExecutionRequest,
}

/// 命令执行结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionOutput {
    /// 是否成功退出。
    pub success: bool,
    /// 退出码。
    pub exit_code: Option<i32>,
    /// 标准输出。
    pub stdout: String,
    /// 标准错误。
    pub stderr: String,
}

/// 执行环境错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ExecutionEnvironmentError {
    /// 请求参数无效。
    #[error("执行请求无效：{0}")]
    InvalidRequest(String),
    /// 环境不可用（如 sandboxed 尚未实现）。
    #[error("执行环境不可用：{0}")]
    Unavailable(String),
    /// 未知环境种类。
    #[error("未知执行环境：{0}")]
    UnknownEnvironment(String),
    /// 执行 I/O 错误。
    #[error("执行 I/O 错误：{0}")]
    Io(String),
    /// 执行超时。
    #[error("命令执行超时（{0}ms）")]
    Timeout(u64),
    /// 执行被取消。
    #[error("命令执行已取消")]
    Cancelled,
}

/// 执行环境端口。
pub trait ExecutionEnvironment: Send + Sync {
    /// 环境种类。
    fn kind(&self) -> ExecutionEnvironmentKind;
    /// 环境能力。
    fn capabilities(&self) -> ExecutionCapabilities;
    /// 检查环境当前是否可用且满足必需能力。
    fn check_available(&self) -> Result<(), ExecutionEnvironmentError>;
    /// 校验并准备执行请求。
    fn prepare(
        &self,
        request: ExecutionRequest,
    ) -> Result<PreparedExecution, ExecutionEnvironmentError>;
    /// 启动进程并返回执行句柄。
    fn spawn(
        &self,
        prepared: PreparedExecution,
        cancel: CancelToken,
    ) -> ExecutionFuture<'_, Result<ExecutionHandle, ExecutionEnvironmentError>>;
}

/// 正在运行或已启动的执行句柄。
#[derive(Debug)]
pub struct ExecutionHandle {
    child: tokio::process::Child,
    timeout_ms: u64,
}

impl ExecutionHandle {
    /// 等待命令结束；支持超时与取消，取消/超时会杀掉进程。
    pub async fn wait(
        self,
        cancel: CancelToken,
    ) -> Result<ExecutionOutput, ExecutionEnvironmentError> {
        let timeout_ms = self.timeout_ms;
        let mut cancel = cancel;
        if *cancel.borrow() {
            return Err(ExecutionEnvironmentError::Cancelled);
        }
        let output_future = self.child.wait_with_output();
        tokio::pin!(output_future);
        tokio::select! {
            _ = cancel.changed() => Err(ExecutionEnvironmentError::Cancelled),
            result = timeout(Duration::from_millis(timeout_ms), output_future) => {
                match result {
                    Err(_) => Err(ExecutionEnvironmentError::Timeout(timeout_ms)),
                    Ok(Err(error)) => Err(ExecutionEnvironmentError::Io(error.to_string())),
                    Ok(Ok(output)) => Ok(ExecutionOutput {
                        success: output.status.success(),
                        exit_code: output.status.code(),
                        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
                    }),
                }
            }
        }
    }

    /// 主动终止已启动的进程。
    pub fn terminate(&mut self) -> Result<(), ExecutionEnvironmentError> {
        self.child
            .start_kill()
            .map_err(|error| ExecutionEnvironmentError::Io(error.to_string()))
    }
}

/// 真实本机执行环境（默认）：不做 OS 级隔离。
#[derive(Debug, Default)]
pub struct NativeExecutionEnvironment;

impl NativeExecutionEnvironment {
    fn validate_request(
        request: ExecutionRequest,
    ) -> Result<PreparedExecution, ExecutionEnvironmentError> {
        if request.program.trim().is_empty() {
            return Err(ExecutionEnvironmentError::InvalidRequest(
                "program 不能为空".to_owned(),
            ));
        }
        if request.timeout_ms == 0 {
            return Err(ExecutionEnvironmentError::InvalidRequest(
                "timeout_ms 必须大于 0".to_owned(),
            ));
        }
        if !request.cwd.is_dir() {
            return Err(ExecutionEnvironmentError::InvalidRequest(format!(
                "工作目录不存在或不是目录：{}",
                request.cwd.display()
            )));
        }
        Ok(PreparedExecution { request })
    }
}

impl ExecutionEnvironment for NativeExecutionEnvironment {
    fn kind(&self) -> ExecutionEnvironmentKind {
        ExecutionEnvironmentKind::Native
    }

    fn capabilities(&self) -> ExecutionCapabilities {
        ExecutionCapabilities {
            kind: ExecutionEnvironmentKind::Native,
            available: true,
            process_isolation: false,
            filesystem_isolation: false,
            network_isolation: false,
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
        Self::validate_request(request)
    }

    fn spawn(
        &self,
        prepared: PreparedExecution,
        cancel: CancelToken,
    ) -> ExecutionFuture<'_, Result<ExecutionHandle, ExecutionEnvironmentError>> {
        Box::pin(async move {
            if *cancel.borrow() {
                return Err(ExecutionEnvironmentError::Cancelled);
            }
            let request = prepared.request;
            let child = Command::new(&request.program)
                .args(&request.args)
                .current_dir(&request.cwd)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true)
                .spawn()
                .map_err(|error| ExecutionEnvironmentError::Io(error.to_string()))?;
            Ok(ExecutionHandle {
                child,
                timeout_ms: request.timeout_ms,
            })
        })
    }
}

/// 沙箱执行环境：当前平台后端未实现时明确不可用（fail closed）。
#[derive(Debug, Default)]
pub struct SandboxedExecutionEnvironment;

impl ExecutionEnvironment for SandboxedExecutionEnvironment {
    fn kind(&self) -> ExecutionEnvironmentKind {
        ExecutionEnvironmentKind::Sandboxed
    }

    fn capabilities(&self) -> ExecutionCapabilities {
        ExecutionCapabilities {
            kind: ExecutionEnvironmentKind::Sandboxed,
            available: false,
            process_isolation: false,
            filesystem_isolation: false,
            network_isolation: false,
            pty_supported: false,
        }
    }

    fn check_available(&self) -> Result<(), ExecutionEnvironmentError> {
        Err(ExecutionEnvironmentError::Unavailable(
            SANDBOX_UNAVAILABLE_REASON.to_owned(),
        ))
    }

    fn prepare(
        &self,
        _request: ExecutionRequest,
    ) -> Result<PreparedExecution, ExecutionEnvironmentError> {
        self.check_available()?;
        Err(ExecutionEnvironmentError::Unavailable(
            SANDBOX_UNAVAILABLE_REASON.to_owned(),
        ))
    }

    fn spawn(
        &self,
        _prepared: PreparedExecution,
        _cancel: CancelToken,
    ) -> ExecutionFuture<'_, Result<ExecutionHandle, ExecutionEnvironmentError>> {
        Box::pin(async {
            Err(ExecutionEnvironmentError::Unavailable(
                SANDBOX_UNAVAILABLE_REASON.to_owned(),
            ))
        })
    }
}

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

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use serde_json::json;
    use tokio::sync::watch;

    use super::{
        CancelToken, ExecutionCapabilities, ExecutionEnvironment, ExecutionEnvironmentError,
        ExecutionEnvironmentKind, ExecutionEnvironmentRegistry, ExecutionEnvironmentResolver,
        ExecutionFuture, ExecutionRequest, NativeExecutionEnvironment, PreparedExecution,
    };
    use crate::config_system::{
        ConfigDefinition, ConfigFuture, ConfigResolver, ConfigValueType, EffectiveScope,
        KEY_EXECUTION_ENVIRONMENT, ResolvedConfig,
    };

    struct StaticResolver(String);

    impl ConfigResolver for StaticResolver {
        fn resolve(
            &self,
            _config_key: &str,
            _scope: &EffectiveScope,
        ) -> ConfigFuture<'_, Result<ResolvedConfig, crate::config_system::ConfigError>> {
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
        ) -> ExecutionFuture<'_, Result<super::ExecutionHandle, ExecutionEnvironmentError>>
        {
            Box::pin(async { Err(ExecutionEnvironmentError::Unavailable("test".to_owned())) })
        }
    }

    fn native_request() -> ExecutionRequest {
        ExecutionRequest {
            program: "rustc".to_owned(),
            args: vec!["--version".to_owned()],
            cwd: std::env::current_dir().expect("当前目录"),
            timeout_ms: 5_000,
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
        });
        let prepared = result.expect("准备只校验路径，不检查可执行文件存在");
        let (_cancel_tx, cancel_rx) = watch::channel(false);
        match environment.spawn(prepared, cancel_rx).await {
            Ok(_) => panic!("不存在的程序应返回 I/O 错误"),
            Err(error) => assert!(matches!(error, ExecutionEnvironmentError::Io(_))),
        }
    }
}
