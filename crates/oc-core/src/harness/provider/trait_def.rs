//! 模型 Provider 端口与统一事件流聚合。
//!
//! `complete()` 除聚合文本、reasoning 与工具调用外，还负责按请求中的
//! `StructuredOutputSpec` 解析并校验 JSON；任何非法输出都拒绝，避免
//! 上层把自由文本误当作结构化结果。

use std::collections::BTreeMap;

use super::catalog::{ModelCapabilities, default_capabilities};
use super::config::ProviderProtocol;
use super::error::ProviderError;
use super::metering::TokenCount;
use super::types::{
    ChatMessage, ChatRequest, ChatResponse, ProviderEvent, ProviderFuture, ProviderStream,
};
use crate::harness::execution::CancelToken;

/// 领域层依赖的模型 Provider 端口。
pub trait ChatProvider: Send + Sync {
    /// Provider 标识（诊断、Hook 与遥测；默认 `custom`）。
    fn provider_name(&self) -> &str {
        "custom"
    }

    /// Provider 协议；未绑定具体协议的包装器或测试替身返回 `None`。
    fn protocol(&self) -> Option<ProviderProtocol> {
        None
    }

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
            if request.structured_output.is_some()
                && !self.capabilities(&request.model).supports_json_schema
            {
                return Err(ProviderError::InvalidRequest(format!(
                    "模型 {} 不支持 JSON Schema 结构化输出",
                    request.model
                )));
            }
            if !self.capabilities(&request.model).supports_vision
                && request.messages.iter().any(ChatMessage::has_image)
            {
                return Err(ProviderError::InvalidRequest(format!(
                    "模型 {} 不支持图片输入",
                    request.model
                )));
            }
            let structured_output = request.structured_output.clone();
            let stream = self.stream(request, cancel).await?;
            let mut response = collect_response(stream).await?;
            if let Some(spec) = structured_output {
                spec.validate()?;
                let value = parse_structured_output(&response, &spec.schema)?;
                response.structured_output = Some(value);
            }
            Ok(response)
        })
    }

    /// 统计请求输入 token；未实现精确计数的适配器返回显式不支持。
    fn count_tokens(
        &self,
        _request: ChatRequest,
        _cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<TokenCount, ProviderError>> {
        Box::pin(async {
            Err(ProviderError::UnsupportedProtocol(
                "当前 Provider 未实现输入 token 精确计数".to_owned(),
            ))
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
    let mut reasoning = BTreeMap::new();
    while let Some(event) = stream.next().await {
        match event? {
            ProviderEvent::TextDelta { delta } => {
                response
                    .content
                    .get_or_insert_with(String::new)
                    .push_str(&delta);
            }
            ProviderEvent::ReasoningCompleted { index, block } => {
                // 同一 index 以最终完成事件为准，避免重复完成帧覆盖错误。
                reasoning.insert(index, block);
            }
            ProviderEvent::ToolCallCompleted { call, .. } => response.tool_calls.push(call),
            ProviderEvent::UsageReported { usage } => response.usage = usage,
            ProviderEvent::ResponseCompleted { finish_reason } => {
                response.finish_reason = finish_reason;
            }
            ProviderEvent::ResponseStarted { .. }
            | ProviderEvent::ReasoningStarted { .. }
            | ProviderEvent::ReasoningDelta { .. }
            | ProviderEvent::ToolCallStarted { .. }
            | ProviderEvent::ToolCallDelta { .. } => {}
        }
    }
    response.reasoning = reasoning.into_values().collect();
    Ok(response)
}

fn parse_structured_output(
    response: &ChatResponse,
    schema: &serde_json::Value,
) -> Result<serde_json::Value, ProviderError> {
    let content = response
        .content
        .as_deref()
        .ok_or_else(|| ProviderError::Protocol("模型未返回结构化输出内容".to_owned()))?;
    let value: serde_json::Value = serde_json::from_str(content)
        .map_err(|error| ProviderError::Protocol(format!("结构化输出不是合法 JSON：{error}")))?;
    let validator = jsonschema::validator_for(schema).map_err(|error| {
        ProviderError::InvalidRequest(format!("结构化输出 schema 无效：{error}"))
    })?;
    validator
        .validate(&value)
        .map_err(|error| ProviderError::Protocol(format!("结构化输出不符合 schema：{error}")))?;
    Ok(value)
}
