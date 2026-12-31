//! 工具统一契约：执行结果、错误、上下文、能力声明、`Tool` 与 `ToolRegistry` 接口。

use std::collections::BTreeSet;
use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

use oc_protocol::{ApprovalRisk, MessageAttachment};
use serde_json::Value;
use tokio::sync::watch;

use crate::harness::clock::{Clock, SystemClock};
use crate::harness::execution::ExecutionEnvironment;
use crate::harness::hooks::{HookContext, HookEvent, HookOutcome, HookPayload, HookRegistry};
use crate::harness::model_policy::ModelExecutionPolicy;
use crate::harness::provider::ToolDefinition;
use crate::harness::settings::HarnessSettings;
use crate::harness::terminal::{ShellResolver, SystemShellResolver};

use super::activation::{InMemoryToolActivation, ToolActivation};
use super::catalog::{ToolCatalog, ToolExposure};

/// 工具执行返回的 boxed future。
pub type ToolFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 工具执行结果；错误文本会作为工具消息回传给模型。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolOutput {
    /// 返回给模型的内容或错误说明。
    pub content: String,
    /// 是否表示工具级失败。
    pub is_error: bool,
    /// 工具结果附带的多模态附件（图片/PDF 等）；文本工具为空。
    pub attachments: Vec<MessageAttachment>,
}

impl ToolOutput {
    /// 构造成功结果。
    pub fn success(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            is_error: false,
            attachments: Vec::new(),
        }
    }

    /// 构造工具级失败结果；失败文本会回传给模型。
    pub fn error(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            is_error: true,
            attachments: Vec::new(),
        }
    }

    /// 追加工具结果附件并返回自身。
    pub fn with_attachments(mut self, attachments: Vec<MessageAttachment>) -> Self {
        self.attachments = attachments;
        self
    }
}

/// 工具执行错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ToolError {
    /// 参数不符合工具 schema。
    #[error("工具参数无效：{0}")]
    InvalidArguments(String),
    /// 路径逃逸出会话工作区。
    #[error("路径超出工作区范围：{0}")]
    PathOutsideWorkspace(String),
    /// 目标路径不是普通文件。
    #[error("目标不是普通文件：{0}")]
    NotAFile(String),
    /// 目标路径是目录。
    #[error("目标是目录：{0}")]
    IsDirectory(String),
    /// 目标文件包含二进制内容，无法按文本读取。
    #[error("目标不是可读取的文本文件（包含二进制内容）：{0}")]
    BinaryFile(String),
    /// 文件系统操作失败。
    #[error("文件系统错误：{0}")]
    Io(String),
    /// 命令执行超时。
    #[error("命令执行超时（{0}ms）")]
    Timeout(u64),
    /// 执行被取消信号中止。
    #[error("工具执行已取消")]
    Cancelled,
    /// 执行环境不可用或执行失败。
    #[error("执行环境错误：{0}")]
    ExecutionEnvironment(String),
    /// MCP 外部工具调用失败。
    #[error("MCP 工具错误：{0}")]
    Mcp(String),
    /// Web 抓取或搜索失败。
    #[error("Web 工具错误：{0}")]
    Web(String),
    /// 长期记忆读写失败。
    #[error("记忆工具错误：{0}")]
    Memory(String),
    /// 后台任务管理失败。
    #[error("后台任务错误：{0}")]
    Background(String),
    /// 子代理委派或管理失败。
    #[error("子代理错误：{0}")]
    Subagent(String),
    /// 定时任务创建、查询或删除失败。
    #[error("定时任务错误：{0}")]
    Cron(String),
    /// 团队创建、消息投递或 inbox 读取失败。
    #[error("团队工具错误：{0}")]
    Team(String),
    /// 用户提问工具校验、等待或持久化失败。
    #[error("用户提问错误：{0}")]
    Question(String),
    /// 会话目标工具或存储失败。
    #[error("目标工具错误：{0}")]
    Goal(String),
    /// Hook 在副作用前阻断了工具动作。
    #[error("Hook 阻断：{0}")]
    HookBlocked(String),
}

/// 工具执行上下文。
#[derive(Clone)]
pub struct ToolContext {
    /// 会话固定的工作目录。
    pub cwd: PathBuf,
    /// 当前会话标识；由执行器注入，单独构造时为空。
    pub session_id: Option<String>,
    /// 当前 run 标识；由执行器注入，用于问题事件关联。
    pub run_id: Option<String>,
    /// 当前 turn 标识；由执行器注入，用于问题事件关联。
    pub turn_id: Option<String>,
    /// 当前工具调用标识；由执行器注入，用于问题恢复时补齐 tool result。
    pub tool_call_id: Option<String>,
    /// 发起调用时的 controller 租约 epoch；回答时必须匹配。
    pub controller_epoch: Option<u64>,
    /// Harness 运行设置。
    pub settings: Arc<HarnessSettings>,
    /// 当前 turn 的取消信号。
    pub cancel: watch::Receiver<bool>,
    /// 已解析的执行环境（默认真实环境，可能为沙箱环境）。
    pub execution: Arc<dyn ExecutionEnvironment>,
    /// 终端 shell 解析器（默认读取本机环境）。
    pub shell_resolver: Arc<dyn ShellResolver>,
    /// 时钟端口；工具需要当前时间时必须经此读取。
    pub clock: Arc<dyn Clock>,
    /// 当前 turn 生效的工具白名单；`None` 表示不限制。
    pub allowed_tools: Option<Arc<BTreeSet<String>>>,
    /// 工具目录端口；发现工具据此判断延迟/已注册工具。
    pub tool_catalog: Option<Arc<dyn ToolCatalog>>,
    /// 当前 turn 的延迟工具激活状态。
    pub tool_activation: Arc<dyn ToolActivation>,
    /// 当前会话的委派深度；顶层会话为 0，子代理会话大于 0。
    pub delegation_depth: u32,
    /// 当前模型步的父模型/锁定策略；子代理工具据此继承或传递锁定。
    pub current_model_policy: Option<ModelExecutionPolicy>,
    /// 可选的 Hook 端口；由 ToolExecutor 注入，独立构造时为 None。
    pub hooks: Option<Arc<HookRegistry>>,
}

impl ToolContext {
    /// 创建工具上下文并规范化工作目录。
    pub fn new(
        cwd: impl AsRef<Path>,
        settings: Arc<HarnessSettings>,
        cancel: watch::Receiver<bool>,
        execution: Arc<dyn ExecutionEnvironment>,
    ) -> Result<Self, ToolError> {
        let cwd = fs::canonicalize(cwd).map_err(|error| ToolError::Io(error.to_string()))?;
        if !cwd.is_dir() {
            return Err(ToolError::IsDirectory(cwd.to_string_lossy().into_owned()));
        }
        Ok(Self {
            cwd,
            session_id: None,
            run_id: None,
            turn_id: None,
            tool_call_id: None,
            controller_epoch: None,
            settings,
            cancel,
            execution,
            shell_resolver: Arc::new(SystemShellResolver::default()),
            clock: Arc::new(SystemClock),
            allowed_tools: None,
            tool_catalog: None,
            tool_activation: Arc::new(InMemoryToolActivation::new()),
            delegation_depth: 0,
            current_model_policy: None,
            hooks: None,
        })
    }

    /// 注入当前会话标识。
    pub fn with_session_id(mut self, session_id: impl Into<String>) -> Self {
        self.session_id = Some(session_id.into());
        self
    }

    /// 注入当前 run 与 turn 标识。
    pub fn with_run_context(
        mut self,
        run_id: impl Into<String>,
        turn_id: impl Into<String>,
    ) -> Self {
        self.run_id = Some(run_id.into());
        self.turn_id = Some(turn_id.into());
        self
    }

    /// 注入发起调用时的 controller 租约 epoch。
    pub fn with_controller_epoch(mut self, epoch: Option<u64>) -> Self {
        self.controller_epoch = epoch;
        self
    }

    /// 注入当前工具调用标识。
    pub fn with_tool_call_id(mut self, tool_call_id: impl Into<String>) -> Self {
        self.tool_call_id = Some(tool_call_id.into());
        self
    }

    /// 注入自定义终端 shell 解析器（组合根或测试替身使用）。
    pub fn with_shell_resolver(mut self, shell_resolver: Arc<dyn ShellResolver>) -> Self {
        self.shell_resolver = shell_resolver;
        self
    }

    /// 注入时钟端口。
    pub fn with_clock(mut self, clock: Arc<dyn Clock>) -> Self {
        self.clock = clock;
        self
    }

    /// 注入当前 turn 的工具白名单。
    pub fn with_allowed_tools(mut self, allowed: Option<Arc<BTreeSet<String>>>) -> Self {
        self.allowed_tools = allowed;
        self
    }

    /// 注入工具目录端口。
    pub fn with_tool_catalog(mut self, catalog: Arc<dyn ToolCatalog>) -> Self {
        self.tool_catalog = Some(catalog);
        self
    }

    /// 注入当前 turn 的延迟工具激活状态。
    pub fn with_tool_activation(mut self, activation: Arc<dyn ToolActivation>) -> Self {
        self.tool_activation = activation;
        self
    }

    /// 注入当前会话的委派深度（0 表示顶层会话）。
    pub fn with_delegation_depth(mut self, delegation_depth: u32) -> Self {
        self.delegation_depth = delegation_depth;
        self
    }

    /// 注入当前模型步的模型策略快照。
    pub fn with_model_policy(mut self, policy: Option<ModelExecutionPolicy>) -> Self {
        self.current_model_policy = policy;
        self
    }

    /// 注入可选 Hook 端口。
    pub fn with_hooks(mut self, hooks: Arc<HookRegistry>) -> Self {
        self.hooks = Some(hooks);
        self
    }

    /// 派发当前工具上下文的 Hook 事件；未注入 Hook 时直接放行。
    pub async fn dispatch_hook(&self, event: HookEvent, payload: HookPayload) -> HookOutcome {
        let Some(hooks) = &self.hooks else {
            return HookOutcome::continue_();
        };
        let scope = crate::harness::hooks::HookScope::new(
            self.session_id.clone().unwrap_or_default(),
            self.run_id.clone().unwrap_or_default(),
            self.turn_id.clone().unwrap_or_default(),
            self.cwd.to_string_lossy().into_owned(),
        );
        hooks
            .evaluate_async(&HookContext::new(event, scope, payload))
            .await
    }
}

/// 工具能力声明，供调度器与策略决定并发/权限。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ToolCapabilities {
    /// 是否只读。
    pub read_only: bool,
    /// 是否修改工作区。
    pub mutating: bool,
    /// 是否访问网络。
    pub network: bool,
    /// 是否启动进程。
    pub process: bool,
}

/// 工具的完整声明。
#[derive(Debug, Clone, PartialEq)]
pub struct ToolSpec {
    /// 工具名称。
    pub name: String,
    /// 用途描述。
    pub description: String,
    /// 参数 JSON Schema。
    pub parameters: Value,
    /// 默认风险等级。
    pub risk: ApprovalRisk,
    /// 能力声明。
    pub capabilities: ToolCapabilities,
}

/// 可执行工具接口。
pub trait Tool: Send + Sync {
    /// 工具唯一名称。
    fn name(&self) -> &str;
    /// 给模型阅读的工具描述。
    fn description(&self) -> &str;
    /// 参数 JSON Schema。
    fn parameters_schema(&self) -> Value;
    /// 默认风险等级。
    fn risk(&self) -> ApprovalRisk;
    /// 默认暴露方式；MCP 适配器等延迟工具覆写为 [`ToolExposure::Deferred`]。
    fn exposure(&self) -> ToolExposure {
        ToolExposure::Eager
    }
    /// 供发现工具检索匹配的短关键词（可选）。
    fn search_hint(&self) -> Option<&str> {
        None
    }
    /// 工具能力声明；默认按风险推断。
    fn capabilities(&self) -> ToolCapabilities {
        match self.risk() {
            ApprovalRisk::Low => ToolCapabilities {
                read_only: true,
                ..ToolCapabilities::default()
            },
            ApprovalRisk::Medium | ApprovalRisk::High => ToolCapabilities {
                mutating: true,
                ..ToolCapabilities::default()
            },
        }
    }
    /// 当前参数下是否可与同批其他工具并发执行。
    ///
    /// 默认只在静态能力为只读且非修改型时返回 `true`；参数敏感工具必须覆写，
    /// 对无法证明安全的参数组合保守返回 `false`。实现必须是纯函数，不得读取
    /// 文件系统、进程、环境变量或依赖外部状态。
    fn concurrency_safe(&self, _arguments: &Value) -> bool {
        let capabilities = self.capabilities();
        capabilities.read_only && !capabilities.mutating
    }
    /// 汇总后的工具声明。
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.name().to_owned(),
            description: self.description().to_owned(),
            parameters: self.parameters_schema(),
            risk: self.risk(),
            capabilities: self.capabilities(),
        }
    }
    /// 执行工具。
    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>>;
}

/// 工具注册表端口。
pub trait ToolRegistry: Send + Sync {
    /// 注册或替换工具。
    fn register(&self, tool: Arc<dyn Tool>);
    /// 按名称移除工具；返回是否存在并被移除。
    fn unregister(&self, name: &str) -> bool;
    /// 按名称解析工具。
    fn get(&self, name: &str) -> Option<Arc<dyn Tool>>;
    /// 返回按名称排序的工具声明。
    fn definitions(&self) -> Vec<ToolDefinition>;
    /// 返回按名称排序的完整工具规格。
    fn specs(&self) -> Vec<ToolSpec>;
    /// 返回已注册工具名称。
    fn names(&self) -> Vec<String>;
    /// 返回当前注册表内全部工具实例的一致快照。
    ///
    /// 默认实现通过 `names` + `get` 组合；并发可变的实现应覆写为一次加锁快照，
    /// 避免模型步捕获工具集合时与注册/卸载交错。
    fn snapshot(&self) -> Vec<Arc<dyn Tool>> {
        self.names()
            .into_iter()
            .filter_map(|name| self.get(&name))
            .collect()
    }
}
