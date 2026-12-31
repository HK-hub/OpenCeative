//! Hook 注册表：进程内监听器（阻塞/后台）、命令 Hook 与审计聚合。

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::Duration;

use futures_util::future::join_all;

use crate::harness::settings::SettingsProvider;
use crate::harness::telemetry::{ATTR_TOOL, TelemetrySink};

use super::background::BackgroundLimiter;
use super::command::CommandHookRunner;
use super::context::HookContext;
use super::event::HookEvent;
use super::listener::{EventListener, ListenerMode};
use super::outcome::{HookOutcome, NamedHookOutcome, merge_outcomes};
use super::scope::HookScope;
use super::settings::{HookFailureMode, HooksSettings};

const EVENT_ATTR: &str = "event";
const LISTENER_TIMEOUT_METRIC: &str = "hook.listener.timeout";
const BACKGROUND_COMPLETED_METRIC: &str = "hook.background.completed";
const BACKGROUND_TIMEOUT_METRIC: &str = "hook.background.timeout";
/// Core/CLI 正常关闭时触发 `SessionEnd` 的稳定原因。
pub const HOOK_SESSION_END_REASON_SHUTDOWN: &str = "shutdown";

/// Hook 注册表：共享、运行期可追加；阻塞监听器并发求值并按注册顺序确定性聚合，
/// 后台监听器在 Tokio 任务中执行且不阻塞主流程。
#[derive(Clone)]
pub struct HookRegistry {
    listeners: Arc<RwLock<Vec<Arc<dyn EventListener>>>>,
    commands: Option<Arc<CommandHookRunner>>,
    settings: Option<Arc<dyn SettingsProvider>>,
    telemetry: Option<Arc<dyn TelemetrySink>>,
    active_sessions: Arc<Mutex<BTreeMap<String, HookScope>>>,
    background: BackgroundLimiter,
}

impl Default for HookRegistry {
    fn default() -> Self {
        Self {
            listeners: Arc::new(RwLock::new(Vec::new())),
            commands: None,
            settings: None,
            telemetry: None,
            active_sessions: Arc::new(Mutex::new(BTreeMap::new())),
            background: BackgroundLimiter::default(),
        }
    }
}

impl HookRegistry {
    /// 空注册表（不执行任何钩子）。
    pub fn empty() -> Self {
        Self::default()
    }

    /// 内置注册表：包含审计监听器。
    pub fn builtin(telemetry: Arc<dyn TelemetrySink>) -> Self {
        let audit_telemetry = Arc::clone(&telemetry);
        let registry = Self {
            telemetry: Some(Arc::clone(&telemetry)),
            background: BackgroundLimiter::new(Some(telemetry)),
            ..Self::default()
        };
        registry.register(Arc::new(AuditHook {
            telemetry: audit_telemetry,
        }));
        registry
    }

    /// 内置注册表并启用配置化命令 Hook（读取热更新后的 `hooks.*` 配置）。
    pub fn builtin_with_settings(
        telemetry: Arc<dyn TelemetrySink>,
        settings: Arc<dyn SettingsProvider>,
    ) -> Self {
        let mut registry = Self::builtin(telemetry);
        registry.commands = Some(Arc::new(CommandHookRunner::with_limiter(
            registry.background.clone(),
        )));
        registry.settings = Some(settings);
        registry
    }

    /// 追加监听器；克隆出的注册表共享同一份列表。
    pub fn register(&self, listener: Arc<dyn EventListener>) {
        self.listeners
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .push(listener);
    }

    /// 是否没有任何 Hook。
    pub fn is_empty(&self) -> bool {
        let in_process_empty = self
            .listeners
            .read()
            .map(|listeners| listeners.is_empty())
            .unwrap_or(true);
        in_process_empty && self.commands.is_none()
    }

    /// 分发一次事件：阻塞监听器与命令 Hook 并发执行并聚合；后台监听器异步执行。
    pub async fn evaluate_async(&self, context: &HookContext) -> HookOutcome {
        let hooks = self.hooks_settings();
        if !hooks.enabled {
            return HookOutcome::continue_();
        }
        self.note_session(context);
        let listeners = self.listeners_snapshot();
        let mut blocking = Vec::new();
        for listener in listeners {
            match listener.mode() {
                ListenerMode::Blocking => blocking.push(listener),
                ListenerMode::Background => {
                    self.spawn_background(listener, context.clone(), hooks.clone());
                }
            }
        }
        let mut outcomes = if hooks.parallel_listeners {
            let pending = blocking
                .into_iter()
                .map(|listener| self.dispatch_blocking(listener, context.clone(), hooks.clone()));
            join_all(pending).await
        } else {
            let mut results = Vec::with_capacity(blocking.len());
            for listener in blocking {
                results.push(
                    self.dispatch_blocking(listener, context.clone(), hooks.clone())
                        .await,
                );
            }
            results
        };
        if let Some(commands) = &self.commands {
            outcomes.extend(commands.evaluate_async(context, &hooks).await);
        }
        let mut merged = merge_outcomes(outcomes);
        merged.truncate_contexts(hooks.max_context_chars);
        merged
    }

    /// 结束本进程内观察到的全部会话：逐会话触发 `SessionEnd` 并清空记录。
    pub async fn end_active_sessions(&self, reason: &str) {
        let sessions: Vec<HookScope> = self
            .active_sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .cloned()
            .collect();
        for scope in sessions {
            let _ = self
                .evaluate_async(&HookContext::session_end(scope, reason))
                .await;
        }
        self.active_sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }

    fn hooks_settings(&self) -> HooksSettings {
        self.settings
            .as_ref()
            .map(|provider| provider.snapshot().as_ref().hooks.clone())
            .unwrap_or_default()
    }

    fn listeners_snapshot(&self) -> Vec<Arc<dyn EventListener>> {
        self.listeners
            .read()
            .map(|listeners| listeners.clone())
            .unwrap_or_default()
    }

    fn note_session(&self, context: &HookContext) {
        let scope = context.scope();
        if scope.session_id().is_empty() {
            return;
        }
        self.active_sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(scope.session_id().to_owned())
            .or_insert_with(|| scope.clone());
    }

    async fn dispatch_blocking(
        &self,
        listener: Arc<dyn EventListener>,
        context: HookContext,
        hooks: HooksSettings,
    ) -> NamedHookOutcome {
        let name = listener.name().to_owned();
        let timeout = Duration::from_millis(hooks.listener_timeout_ms);
        match tokio::time::timeout(timeout, listener.on_event(&context)).await {
            Ok(outcome) => NamedHookOutcome { name, outcome },
            Err(_) => {
                let event = context.event();
                tracing::warn!(listener = %name, event = event.as_str(), "Hook 监听器执行超时");
                self.counter(LISTENER_TIMEOUT_METRIC, event);
                let outcome = match hooks.listener_failure_mode {
                    HookFailureMode::Continue => HookOutcome::continue_(),
                    HookFailureMode::Block => HookOutcome::block("监听器执行超时"),
                };
                NamedHookOutcome { name, outcome }
            }
        }
    }

    fn spawn_background(
        &self,
        listener: Arc<dyn EventListener>,
        context: HookContext,
        hooks: HooksSettings,
    ) {
        let Some(slot) = self
            .background
            .try_acquire(hooks.max_background_tasks, context.event())
        else {
            tracing::warn!(
                listener = listener.name(),
                event = context.event().as_str(),
                "后台 Hook 监听器超过并发上限，已丢弃本次执行"
            );
            return;
        };
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            tracing::warn!(
                listener = listener.name(),
                "无 Tokio 运行时，跳过后台 Hook 监听器"
            );
            return;
        };
        let telemetry = self.telemetry.clone();
        handle.spawn(async move {
            let _slot = slot;
            let name = listener.name().to_owned();
            let event = context.event();
            let timeout = Duration::from_millis(hooks.listener_timeout_ms);
            match tokio::time::timeout(timeout, listener.on_event(&context)).await {
                Ok(outcome) => {
                    if let Some(reason) = outcome.block_reason() {
                        tracing::warn!(
                            listener = %name,
                            event = event.as_str(),
                            %reason,
                            "后台 Hook 返回阻断判定，按观察模式忽略"
                        );
                    }
                    counter(telemetry.as_ref(), BACKGROUND_COMPLETED_METRIC, event);
                }
                Err(_) => {
                    tracing::warn!(listener = %name, event = event.as_str(), "后台 Hook 执行超时");
                    counter(telemetry.as_ref(), BACKGROUND_TIMEOUT_METRIC, event);
                }
            }
        });
    }

    fn counter(&self, metric: &'static str, event: HookEvent) {
        counter(self.telemetry.as_ref(), metric, event);
    }
}

fn counter(telemetry: Option<&Arc<dyn TelemetrySink>>, metric: &'static str, event: HookEvent) {
    if let Some(telemetry) = telemetry {
        telemetry.counter(metric, 1, &[(EVENT_ATTR, event.as_str())]);
    }
}

/// 内置审计监听器：按事件记录计数与低敏属性，不改变执行。
pub struct AuditHook {
    telemetry: Arc<dyn TelemetrySink>,
}

impl AuditHook {
    /// 创建审计监听器。
    pub fn new(telemetry: Arc<dyn TelemetrySink>) -> Self {
        Self { telemetry }
    }
}

impl EventListener for AuditHook {
    fn name(&self) -> &str {
        "audit"
    }

    fn on_event<'a>(&'a self, context: &'a HookContext) -> super::HookFuture<'a, HookOutcome> {
        let metric = audit_metric(context.event());
        match context.tool_name() {
            Some(tool) => self.telemetry.counter(metric, 1, &[(ATTR_TOOL, tool)]),
            None => self.telemetry.counter(metric, 1, &[]),
        }
        Box::pin(async { HookOutcome::continue_() })
    }
}

fn audit_metric(event: HookEvent) -> &'static str {
    match event {
        HookEvent::SessionStart => "hook.session.start",
        HookEvent::SessionReady => "hook.session.ready",
        HookEvent::SessionEnd => "hook.session.end",
        HookEvent::InstructionsLoaded => "hook.instructions.loaded",
        HookEvent::EnvironmentResolved => "hook.environment.resolved",
        HookEvent::CwdChanged => "hook.cwd.changed",
        HookEvent::ConfigChange => "hook.config.change",
        HookEvent::UserPromptSubmit => "hook.prompt.submit",
        HookEvent::TurnStart => "hook.turn.start",
        HookEvent::PreStep => "hook.step.pre",
        HookEvent::StepStarted => "hook.step.started",
        HookEvent::StepEnded => "hook.step.ended",
        HookEvent::PromptAssemble => "hook.prompt.assemble",
        HookEvent::PromptAssembled => "hook.prompt.assembled",
        HookEvent::ContextReady => "hook.context.ready",
        HookEvent::ModelResolved => "hook.model.resolved",
        HookEvent::PreModelSwitch => "hook.model.switch.pre",
        HookEvent::PostModelSwitch => "hook.model.switch.post",
        HookEvent::PreModelRequest => "hook.model.pre",
        HookEvent::PostModelRequest => "hook.model.post",
        HookEvent::RequestFinish => "hook.request.finish",
        HookEvent::ModelRequestFailed => "hook.model.failed",
        HookEvent::PreToolUse => "hook.tool.pre",
        HookEvent::PostToolUse => "hook.tool.post",
        HookEvent::PostToolUseFailure => "hook.tool.failure",
        HookEvent::PostToolBatch => "hook.tool.batch",
        HookEvent::PermissionRequest => "hook.permission.request",
        HookEvent::PermissionDenied => "hook.permission.denied",
        HookEvent::FileChanged => "hook.file.changed",
        HookEvent::PreCompact => "hook.compact.pre",
        HookEvent::PostCompact => "hook.compact.post",
        HookEvent::TaskCreated => "hook.task.created",
        HookEvent::TaskCompleted => "hook.task.completed",
        HookEvent::WorktreeCreate => "hook.worktree.create",
        HookEvent::WorktreeRemove => "hook.worktree.remove",
        HookEvent::Notification => "hook.notification",
        HookEvent::Stop => "hook.stop",
        HookEvent::StopFailure => "hook.stop.failure",
        HookEvent::Interrupt => "hook.interrupt",
        HookEvent::SubagentStart => "hook.subagent.start",
        HookEvent::SubagentStop => "hook.subagent.stop",
    }
}
