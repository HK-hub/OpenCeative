//! 工具执行上下文：会话工作区、端口注入与 Hook 派发。

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokio::sync::watch;

use crate::harness::clock::{Clock, SystemClock};
use crate::harness::execution::ExecutionEnvironment;
use crate::harness::hooks::{HookContext, HookEvent, HookOutcome, HookPayload, HookRegistry};
use crate::harness::model_policy::ModelExecutionPolicy;
use crate::harness::settings::HarnessSettings;
use crate::harness::terminal::{ShellResolver, SystemShellResolver};

use super::activation::{InMemoryToolActivation, ToolActivation};
use super::catalog::ToolCatalog;
use super::contract::ToolError;

/// 工具执行上下文。
#[derive(Clone)]
pub struct ToolContext {
    /// 会话固定的工作目录。
    pub cwd: PathBuf,
    /// 会话显式授权的附加目录（仅绝对路径可进入，相对路径仍限主 cwd）。
    pub additional_dirs: Vec<PathBuf>,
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
            additional_dirs: Vec::new(),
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

    /// 注入会话显式授权的附加工作目录（规范化绝对路径）。
    pub fn with_additional_dirs(mut self, additional_dirs: Vec<PathBuf>) -> Self {
        self.additional_dirs = additional_dirs;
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
