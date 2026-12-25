//! 模型 Provider 端口与统一事件流聚合。

use super::catalog::{ModelCapabilities, default_capabilities};
use super::error::ProviderError;
use super::types::{ChatRequest, ChatResponse, ProviderEvent, ProviderFuture, ProviderStream};
use crate::harness::execution::CancelToken;

/// 领域层依赖的模型 Provider 端口。
pub trait ChatProvider: Send + Sync {
    /// 返回指定模型的能力声明。
    fn capabilities(&self, model: &str) -> ModelCapabilities {
        default_capabilities(model)
    }

    /// 发起流式请求并返回统一事件流。
    fn stream(
        &self,
        request: ChatRequest,
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<ProviderStream, ProviderError>>;

    /// 消费完整事件流并返回聚合响应。
    fn complete(
        &self,
        request: ChatRequest,
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<ChatResponse, ProviderError>> {
        Box::pin(async move {
            let stream = self.stream(request, cancel).await?;
            collect_response(stream).await
        })
    }

    /// 返回 Provider 是否具备可用配置。
    fn is_configured(&self) -> bool {
        true
    }
}

/// 将统一事件流聚合为完整响应。
pub async fn collect_response(mut stream: ProviderStream) -> Result<ChatResponse, ProviderError> {
    use futures_util::StreamExt;

    let mut response = ChatResponse::default();
    while let Some(event) = stream.next().await {
        match event? {
            ProviderEvent::TextDelta(delta) => {
                response
                    .content
                    .get_or_insert_with(String::new)
                    .push_str(&delta);
            }
            ProviderEvent::ToolCallCompleted { call, .. } => response.tool_calls.push(call),
            ProviderEvent::UsageReported(usage) => response.usage = usage,
            ProviderEvent::ResponseStarted { .. }
            | ProviderEvent::ReasoningDelta(_)
            | ProviderEvent::ToolCallStarted { .. }
            | ProviderEvent::ToolCallDelta { .. }
            | ProviderEvent::ResponseCompleted { .. } => {}
        }
    }
    Ok(response)
}
