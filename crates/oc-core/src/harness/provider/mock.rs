//! 用于确定性测试与录制的脚本化 Provider。

use std::collections::VecDeque;
use std::sync::Mutex;

use super::error::ProviderError;
use super::metering::TokenCount;
use super::token_count::TiktokenInputCounter;
use super::trait_def::ChatProvider;
use super::types::{
    ChatRequest, ChatResponse, ProviderEvent, ProviderFuture, ProviderStream, ReasoningKind,
};
use crate::harness::execution::CancelToken;

/// 用于确定性测试与录制的脚本化 Provider。
#[derive(Debug, Default)]
pub struct MockProvider {
    responses: Mutex<VecDeque<Result<ChatResponse, ProviderError>>>,
    requests: Mutex<Vec<ChatRequest>>,
    token_counter: TiktokenInputCounter,
}

impl MockProvider {
    /// 使用预置响应队列创建 Mock Provider。
    pub fn new(responses: Vec<ChatResponse>) -> Self {
        Self {
            responses: Mutex::new(responses.into_iter().map(Ok).collect()),
            requests: Mutex::new(Vec::new()),
            token_counter: TiktokenInputCounter::default(),
        }
    }

    /// 追加一条脚本化响应。
    pub fn push_response(&self, response: ChatResponse) {
        self.lock_responses().push_back(Ok(response));
    }

    /// 追加一条脚本化错误，用于验证恢复、失败与取消路径。
    pub fn push_error(&self, error: ProviderError) {
        self.lock_responses().push_back(Err(error));
    }

    /// 返回已记录的全部请求快照。
    pub fn recorded_requests(&self) -> Vec<ChatRequest> {
        self.lock_requests().clone()
    }

    fn lock_responses(
        &self,
    ) -> std::sync::MutexGuard<'_, VecDeque<Result<ChatResponse, ProviderError>>> {
        self.responses
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn lock_requests(&self) -> std::sync::MutexGuard<'_, Vec<ChatRequest>> {
        self.requests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl ChatProvider for MockProvider {
    fn provider_name(&self) -> &str {
        "mock"
    }

    fn count_tokens(
        &self,
        request: ChatRequest,
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<TokenCount, ProviderError>> {
        Box::pin(async move {
            if *cancel.borrow() {
                return Err(ProviderError::Cancelled);
            }
            Ok(self.token_counter.count_for_model(&request))
        })
    }

    fn stream(
        &self,
        request: ChatRequest,
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<ProviderStream, ProviderError>> {
        Box::pin(async move {
            self.lock_requests().push(request.clone());
            if *cancel.borrow() {
                return Err(ProviderError::Cancelled);
            }
            let response = self
                .lock_responses()
                .pop_front()
                .ok_or_else(|| ProviderError::Protocol("MockProvider 响应已耗尽".to_owned()))??;
            let mut events: Vec<Result<ProviderEvent, ProviderError>> = Vec::new();
            events.push(Ok(ProviderEvent::ResponseStarted {
                model: request.model,
            }));
            for (index, block) in response.reasoning.into_iter().enumerate() {
                events.push(Ok(ProviderEvent::ReasoningStarted {
                    index,
                    item_id: block.provider_item_id.clone(),
                }));
                if block.kind == ReasoningKind::Text && !block.text.is_empty() {
                    events.push(Ok(ProviderEvent::ReasoningDelta {
                        index,
                        delta: block.text.clone(),
                    }));
                }
                events.push(Ok(ProviderEvent::ReasoningCompleted { index, block }));
            }
            if let Some(content) = response.content {
                events.push(Ok(ProviderEvent::TextDelta { delta: content }));
            }
            for (index, call) in response.tool_calls.into_iter().enumerate() {
                events.push(Ok(ProviderEvent::ToolCallStarted {
                    index,
                    id: call.id.clone(),
                    name: call.name.clone(),
                }));
                events.push(Ok(ProviderEvent::ToolCallDelta {
                    index,
                    arguments_delta: call.arguments.clone(),
                }));
                events.push(Ok(ProviderEvent::ToolCallCompleted { index, call }));
            }
            events.push(Ok(ProviderEvent::UsageReported {
                usage: response.usage,
            }));
            events.push(Ok(ProviderEvent::ResponseCompleted {
                finish_reason: response.finish_reason.clone(),
            }));
            let stream: ProviderStream = Box::pin(futures_util::stream::iter(events));
            Ok(stream)
        })
    }
}
