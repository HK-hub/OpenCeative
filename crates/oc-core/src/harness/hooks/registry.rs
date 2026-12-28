//! Hook 注册表与内置审计钩子。

use std::sync::{Arc, Mutex};

use crate::harness::telemetry::TelemetrySink;

use super::ports::Hook;
use super::types::{HookContext, HookDecision, HookEvent};

/// Hook 注册表：按注册顺序求值，首个 `Block` 生效。
#[derive(Clone, Default)]
pub struct HookRegistry {
    hooks: Vec<Arc<dyn Hook>>,
}

impl HookRegistry {
    /// 空注册表（不执行任何钩子）。
    pub fn empty() -> Self {
        Self::default()
    }

    /// 内置注册表：仅包含审计钩子（记录 pre/post 计数）。
    pub fn builtin(telemetry: Arc<dyn TelemetrySink>) -> Self {
        let mut registry = Self::empty();
        registry.register(Arc::new(AuditHook { telemetry }));
        registry
    }

    /// 追加钩子。
    pub fn register(&mut self, hook: Arc<dyn Hook>) {
        self.hooks.push(hook);
    }

    /// 是否没有任何钩子。
    pub fn is_empty(&self) -> bool {
        self.hooks.is_empty()
    }

    /// 依次求值，返回首个阻断决策或放行。
    pub fn evaluate(&self, context: &HookContext) -> HookDecision {
        for hook in &self.hooks {
            if let HookDecision::Block { reason } = hook.on_event(context) {
                return HookDecision::Block {
                    reason: format!("[{}] {reason}", hook.name()),
                };
            }
        }
        HookDecision::Continue
    }
}

/// 内置审计钩子：记录 pre/post 工具事件计数，不改变执行。
pub struct AuditHook {
    telemetry: Arc<dyn TelemetrySink>,
}

impl Hook for AuditHook {
    fn name(&self) -> &'static str {
        "audit"
    }

    fn on_event(&self, context: &HookContext) -> HookDecision {
        let metric = match context.event {
            HookEvent::PreToolUse => "hook.tool.pre",
            HookEvent::PostToolUse => "hook.tool.post",
        };
        self.telemetry
            .counter(metric, 1, &[("tool", context.tool_name.as_str())]);
        HookDecision::Continue
    }
}

/// 记录被阻断次数的测试/观测辅助钩子。
pub struct RecordingHook {
    name: &'static str,
    events: Mutex<Vec<HookEvent>>,
    block_on: Option<HookEvent>,
    reason: String,
}

impl RecordingHook {
    /// 创建记录型钩子；`block_on` 指定要阻断的事件。
    pub fn new(name: &'static str, block_on: Option<HookEvent>, reason: impl Into<String>) -> Self {
        Self {
            name,
            events: Mutex::new(Vec::new()),
            block_on,
            reason: reason.into(),
        }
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
            events.push(context.event);
        }
        if self.block_on == Some(context.event) {
            HookDecision::Block {
                reason: self.reason.clone(),
            }
        } else {
            HookDecision::Continue
        }
    }
}
