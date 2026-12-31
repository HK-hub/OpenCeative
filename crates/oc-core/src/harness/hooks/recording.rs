//! 记录型 Hook 监听器：记录事件序列并可配置阻断/允许/注入/输入输出改写。

use std::sync::Mutex;

use serde_json::Value;

use super::{EventListener, HookContext, HookEvent, HookFuture, HookOutcome};

/// 记录事件序列并可配置结果的测试与观测辅助监听器。
pub struct RecordingHook {
    name: String,
    events: Mutex<Vec<HookEvent>>,
    block_on: Option<HookEvent>,
    reason: String,
    allow_on: Option<HookEvent>,
    inject_on: Option<HookEvent>,
    injected: String,
    updated_input_on: Option<HookEvent>,
    updated_input: Option<Value>,
    updated_output_on: Option<HookEvent>,
    updated_output: Option<String>,
    retry_on: Option<HookEvent>,
    retry_reason: String,
}

impl RecordingHook {
    /// 创建记录型监听器；`block_on` 指定要阻断的事件。
    pub fn new(
        name: impl Into<String>,
        block_on: Option<HookEvent>,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            events: Mutex::new(Vec::new()),
            block_on,
            reason: reason.into(),
            allow_on: None,
            inject_on: None,
            injected: String::new(),
            updated_input_on: None,
            updated_input: None,
            updated_output_on: None,
            updated_output: None,
            retry_on: None,
            retry_reason: String::new(),
        }
    }

    /// 配置在指定事件上返回附加上下文。
    pub fn with_injection(mut self, event: HookEvent, context: impl Into<String>) -> Self {
        self.inject_on = Some(event);
        self.injected = context.into();
        self
    }

    /// 配置在指定事件上返回显式允许。
    pub fn with_allow(mut self, event: HookEvent) -> Self {
        self.allow_on = Some(event);
        self
    }

    /// 配置在指定事件上改写工具输入。
    pub fn with_updated_input(mut self, event: HookEvent, input: Value) -> Self {
        self.updated_input_on = Some(event);
        self.updated_input = Some(input);
        self
    }

    /// 配置在指定事件上改写工具输出。
    pub fn with_updated_output(mut self, event: HookEvent, output: impl Into<String>) -> Self {
        self.updated_output_on = Some(event);
        self.updated_output = Some(output.into());
        self
    }

    /// 配置在指定事件上请求重试。
    pub fn with_retry(mut self, event: HookEvent, reason: impl Into<String>) -> Self {
        self.retry_on = Some(event);
        self.retry_reason = reason.into();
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

impl EventListener for RecordingHook {
    fn name(&self) -> &str {
        &self.name
    }

    fn on_event<'a>(&'a self, context: &'a HookContext) -> HookFuture<'a, HookOutcome> {
        let event = context.event();
        if let Ok(mut events) = self.events.lock() {
            events.push(event);
        }
        let outcome = if self.block_on == Some(event) {
            HookOutcome::block(self.reason.clone())
        } else {
            let mut outcome = HookOutcome::continue_();
            if self.allow_on == Some(event) {
                outcome = outcome.with_allow();
            }
            if self.updated_input_on == Some(event)
                && let Some(input) = &self.updated_input
            {
                outcome = outcome.with_updated_input(input.clone());
            }
            if self.updated_output_on == Some(event)
                && let Some(output) = &self.updated_output
            {
                outcome = outcome.with_updated_output(output.clone());
            }
            if self.inject_on == Some(event) {
                outcome = outcome.with_context(self.injected.clone());
            }
            if self.retry_on == Some(event) {
                outcome = outcome.with_retry(self.retry_reason.clone());
            }
            outcome
        };
        Box::pin(async move { outcome })
    }
}
