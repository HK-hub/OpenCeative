//! Hook 注册表与内置审计钩子。

use std::sync::{Arc, Mutex, PoisonError, RwLock};

use crate::harness::settings::SettingsProvider;
use crate::harness::telemetry::TelemetrySink;

use super::command::CommandHookRunner;
use super::ports::Hook;
use super::types::{HookContext, HookDecision, HookEvent, HookPayload};

/// Hook 注册表：共享、可运行期追加；按注册顺序求值，首个 `Block` 短路，
/// 其余 `Inject` 上下文按注册顺序合并。
#[derive(Clone, Default)]
pub struct HookRegistry {
    hooks: Arc<RwLock<Vec<Arc<dyn Hook>>>>,
    commands: Option<Arc<CommandHookRunner>>,
}

impl HookRegistry {
    /// 空注册表（不执行任何钩子）。
    pub fn empty() -> Self {
        Self::default()
    }

    /// 内置注册表：仅包含审计钩子（记录四类事件计数）。
    pub fn builtin(telemetry: Arc<dyn TelemetrySink>) -> Self {
        let registry = Self::empty();
        registry.register(Arc::new(AuditHook { telemetry }));
        registry
    }

    /// 内置注册表并启用配置化命令 Hook（读取热更新后的 `hooks.commands`）。
    pub fn builtin_with_settings(
        telemetry: Arc<dyn TelemetrySink>,
        settings: Arc<dyn SettingsProvider>,
    ) -> Self {
        let mut registry = Self::builtin(telemetry);
        registry.commands = Some(Arc::new(CommandHookRunner::new(settings)));
        registry
    }

    /// 追加钩子；克隆出的注册表共享同一份列表。
    pub fn register(&self, hook: Arc<dyn Hook>) {
        self.hooks
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .push(hook);
    }

    /// 是否没有任何钩子。
    pub fn is_empty(&self) -> bool {
        let in_process_empty = self
            .hooks
            .read()
            .map(|hooks| hooks.is_empty())
            .unwrap_or(true);
        in_process_empty && self.commands.is_none()
    }

    /// 依次求值：首个 `Block` 生效并带 `[hook名]` 前缀；否则合并全部 `Inject` 上下文。
    pub fn evaluate(&self, context: &HookContext) -> HookDecision {
        // 先克隆列表再调用钩子：不持锁执行用户代码，允许钩子运行期注册且避免重入死锁。
        let hooks: Vec<Arc<dyn Hook>> = self
            .hooks
            .read()
            .map(|hooks| hooks.clone())
            .unwrap_or_default();
        let mut contexts = Vec::new();
        for hook in hooks {
            match hook.on_event(context) {
                HookDecision::Continue => {}
                HookDecision::Block { reason } => {
                    return HookDecision::Block {
                        reason: format!("[{}] {reason}", hook.name()),
                    };
                }
                HookDecision::Inject { context } => {
                    let text = context.trim();
                    if !text.is_empty() {
                        contexts.push(format!("[{}]\n{text}", hook.name()));
                    }
                }
            }
        }
        if contexts.is_empty() {
            HookDecision::Continue
        } else {
            HookDecision::Inject {
                context: contexts.join("\n\n"),
            }
        }
    }

    /// 异步求值：进程内 Hook 求值后再执行配置化命令 Hook。
    pub async fn evaluate_async(&self, context: &HookContext) -> HookDecision {
        let mut contexts = Vec::new();
        match self.evaluate(context) {
            HookDecision::Continue => {}
            HookDecision::Block { reason } => return HookDecision::Block { reason },
            HookDecision::Inject { context } => contexts.push(context),
        }
        if let Some(commands) = &self.commands {
            match commands.evaluate(context).await {
                HookDecision::Continue => {}
                HookDecision::Block { reason } => return HookDecision::Block { reason },
                HookDecision::Inject { context } => contexts.push(context),
            }
        }
        if contexts.is_empty() {
            HookDecision::Continue
        } else {
            HookDecision::Inject {
                context: contexts.join("\n\n"),
            }
        }
    }
}

/// 内置审计钩子：记录四类 Hook 事件计数与低敏属性，不改变执行。
pub struct AuditHook {
    telemetry: Arc<dyn TelemetrySink>,
}

impl Hook for AuditHook {
    fn name(&self) -> &'static str {
        "audit"
    }

    fn on_event(&self, context: &HookContext) -> HookDecision {
        match context.event() {
            HookEvent::SessionStart => {
                self.telemetry.counter("hook.session.start", 1, &[]);
            }
            HookEvent::SessionEnd => {
                self.telemetry.counter("hook.session.end", 1, &[]);
            }
            HookEvent::SubagentStart => {
                self.telemetry.counter("hook.subagent.start", 1, &[]);
            }
            HookEvent::SubagentStop => {
                self.telemetry.counter("hook.subagent.stop", 1, &[]);
            }
            HookEvent::UserPromptSubmit => {
                self.telemetry.counter("hook.prompt.submit", 1, &[]);
            }
            HookEvent::PreToolUse => {
                self.telemetry.counter(
                    "hook.tool.pre",
                    1,
                    &[("tool", context.tool_name().unwrap_or(""))],
                );
            }
            HookEvent::PostToolUse => {
                self.telemetry.counter(
                    "hook.tool.post",
                    1,
                    &[("tool", context.tool_name().unwrap_or(""))],
                );
            }
            HookEvent::Stop => {
                if let HookPayload::Stop { outcome, .. } = context.payload() {
                    self.telemetry
                        .counter("hook.stop", 1, &[("outcome", outcome.as_str())]);
                }
            }
            HookEvent::PreCompact => {
                self.telemetry.counter("hook.compact.pre", 1, &[]);
            }
            HookEvent::PostCompact => {
                self.telemetry.counter("hook.compact.post", 1, &[]);
            }
        }
        HookDecision::Continue
    }
}

/// 记录事件序列并可配置阻断/上下文注入的测试与观测辅助钩子。
pub struct RecordingHook {
    name: &'static str,
    events: Mutex<Vec<HookEvent>>,
    block_on: Option<HookEvent>,
    reason: String,
    inject_on: Option<HookEvent>,
    injected: String,
}

impl RecordingHook {
    /// 创建记录型钩子；`block_on` 指定要阻断的事件。
    pub fn new(name: &'static str, block_on: Option<HookEvent>, reason: impl Into<String>) -> Self {
        Self {
            name,
            events: Mutex::new(Vec::new()),
            block_on,
            reason: reason.into(),
            inject_on: None,
            injected: String::new(),
        }
    }

    /// 配置在指定事件上返回 `Inject` 上下文。
    pub fn with_injection(mut self, event: HookEvent, context: impl Into<String>) -> Self {
        self.inject_on = Some(event);
        self.injected = context.into();
        self
    }

    /// 已观察到的事件序列。
    pub fn events(&self) -> Vec<HookEvent> {
        self.events
            .lock()
            .map(|events| events.clone())
            .unwrap_or_default()
    }
}

impl Hook for RecordingHook {
    fn name(&self) -> &'static str {
        self.name
    }

    fn on_event(&self, context: &HookContext) -> HookDecision {
        if let Ok(mut events) = self.events.lock() {
            events.push(context.event());
        }
        if self.block_on == Some(context.event()) {
            HookDecision::Block {
                reason: self.reason.clone(),
            }
        } else if self.inject_on == Some(context.event()) {
            HookDecision::Inject {
                context: self.injected.clone(),
            }
        } else {
            HookDecision::Continue
        }
    }
}
