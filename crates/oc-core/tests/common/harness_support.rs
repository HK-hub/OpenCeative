//! Harness 测试共享 Provider 响应构造。

use std::sync::{Mutex, PoisonError};

use oc_core::harness::{
    ChatResponse, EventListener, HookContext, HookFuture, HookOutcome, ProviderToolCall,
    StopOutcome,
};

/// 构造一次工具调用响应。
pub fn tool_response(call_id: &str, tool_name: &str, arguments: &str) -> ChatResponse {
    ChatResponse {
        content: None,
        reasoning: Vec::new(),
        tool_calls: vec![ProviderToolCall {
            id: call_id.to_owned(),
            name: tool_name.to_owned(),
            arguments: arguments.to_owned(),
        }],
        usage: Default::default(),
        structured_output: None,
        finish_reason: None,
    }
}

/// 构造一次最终文本响应。
pub fn final_response(content: &str) -> ChatResponse {
    ChatResponse {
        content: Some(content.to_owned()),
        reasoning: Vec::new(),
        tool_calls: Vec::new(),
        usage: Default::default(),
        structured_output: None,
        finish_reason: None,
    }
}

/// Stop Hook 测试探针：记录 Stop 观察序列，并可选择在首次 Stop 时阻断续跑。
#[derive(Default)]
pub struct StopProbe {
    seen: Mutex<Vec<(StopOutcome, bool, Option<String>)>>,
    block_first: bool,
}

impl StopProbe {
    /// 仅观察，不阻断。
    pub fn observe() -> Self {
        Self::default()
    }

    /// 首次 Stop（`stop_hook_active=false`）阻断，续跑后放行。
    pub fn blocking_first() -> Self {
        Self {
            block_first: true,
            ..Self::default()
        }
    }

    /// 已观察到的 `(outcome, stop_hook_active, last_assistant_message)` 序列。
    pub fn seen(&self) -> Vec<(StopOutcome, bool, Option<String>)> {
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl EventListener for StopProbe {
    fn name(&self) -> &str {
        "stop-probe"
    }

    fn on_event<'a>(&'a self, context: &'a HookContext) -> HookFuture<'a, HookOutcome> {
        let Some(payload) = context.stop_payload() else {
            return Box::pin(async { HookOutcome::continue_() });
        };
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((
                payload.outcome,
                payload.stop_hook_active,
                payload.last_assistant_message.clone(),
            ));
        let outcome = if self.block_first && !payload.stop_hook_active {
            HookOutcome::block("请确认测试通过")
        } else {
            HookOutcome::continue_()
        };
        Box::pin(async move { outcome })
    }
}
