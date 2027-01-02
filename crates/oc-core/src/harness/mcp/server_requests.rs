//! MCP 服务端主动请求（Sampling/Elicitation）的处理端口与安全默认实现。

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use serde_json::Value;

use crate::harness::provider::{ChatMessage, ChatProvider, ChatRequest};

use super::elicitation::McpElicitationBroker;

/// 服务端采样请求（协议无关简化值对象）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpSamplingRequest {
    /// 可选系统提示。
    pub system_prompt: Option<String>,
    /// 消息列表（role/content）。
    pub messages: Vec<McpSamplingMessage>,
    /// 最大输出 token。
    pub max_tokens: u32,
}

/// 采样消息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpSamplingMessage {
    /// `user` 或 `assistant`。
    pub role: String,
    /// 文本内容；非文本块以占位文本表示。
    pub content: String,
}

/// 采样响应。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpSamplingResponse {
    /// 实际使用的模型。
    pub model: String,
    /// 助手文本。
    pub text: String,
    /// 可选停止原因。
    pub stop_reason: Option<String>,
}

/// Elicitation 请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpElicitationRequest {
    /// 展示给用户的提示。
    pub message: String,
    /// 表单模式请求 schema。
    pub schema: Option<Value>,
    /// URL 模式目标地址。
    pub url: Option<String>,
}

/// Elicitation 用户决定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpElicitationAction {
    /// 接受并返回数据。
    Accept,
    /// 拒绝。
    Decline,
    /// 取消请求。
    Cancel,
}

/// Elicitation 响应。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpElicitationResponse {
    /// 用户决定。
    pub action: McpElicitationAction,
    /// 用户输入数据。
    pub content: Option<Value>,
}

/// 服务端请求异步结果类型。
pub type McpServerRequestFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, String>> + Send + 'a>>;

/// MCP 服务端主动请求处理端口。
///
/// 服务端输入属于不可信边界：实现必须执行大小/字段校验与必要的用户审批，
/// 不得绕过本地权限、预算或脱敏策略。
pub trait McpServerRequestHandler: Send + Sync {
    /// 处理 Sampling 请求。
    fn sample(
        &self,
        request: McpSamplingRequest,
    ) -> McpServerRequestFuture<'_, McpSamplingResponse>;
    /// 处理 Elicitation 请求。
    fn elicit(
        &self,
        request: McpElicitationRequest,
    ) -> McpServerRequestFuture<'_, McpElicitationResponse>;
}

/// 安全默认实现：Sampling 拒绝、Elicitation 一律 Decline。
#[derive(Debug, Default, Clone, Copy)]
pub struct DenyMcpServerRequestHandler;

impl McpServerRequestHandler for DenyMcpServerRequestHandler {
    fn sample(
        &self,
        _request: McpSamplingRequest,
    ) -> McpServerRequestFuture<'_, McpSamplingResponse> {
        Box::pin(async { Err("未配置 MCP Sampling 处理器".to_owned()) })
    }

    fn elicit(
        &self,
        _request: McpElicitationRequest,
    ) -> McpServerRequestFuture<'_, McpElicitationResponse> {
        Box::pin(async {
            Ok(McpElicitationResponse {
                action: McpElicitationAction::Decline,
                content: None,
            })
        })
    }
}

/// 使用当前 Harness ChatProvider 执行 MCP Sampling 的安全实现。
///
/// 只把服务端提供的消息映射为无工具、无本地上下文的模型请求，并限制
/// 输入规模与输出 token；Elicitation 仍一律 Decline，等待后续 UI 端口接入。
pub struct ProviderMcpServerRequestHandler {
    provider: Arc<dyn ChatProvider>,
    model: String,
    elicitation: Option<Arc<McpElicitationBroker>>,
}

impl ProviderMcpServerRequestHandler {
    /// 创建采样处理器。
    pub fn new(provider: Arc<dyn ChatProvider>, model: impl Into<String>) -> Self {
        Self {
            provider,
            model: model.into(),
            elicitation: None,
        }
    }

    /// 注入交互式 Elicitation 代理；未注入时保持安全默认 Decline。
    pub fn with_elicitation(mut self, broker: Arc<McpElicitationBroker>) -> Self {
        self.elicitation = Some(broker);
        self
    }
}

const MAX_SAMPLING_MESSAGES: usize = 32;
const MAX_SAMPLING_CHARS: usize = 32_000;
const MAX_SAMPLING_OUTPUT_TOKENS: u32 = 2_048;

impl McpServerRequestHandler for ProviderMcpServerRequestHandler {
    fn sample(
        &self,
        request: McpSamplingRequest,
    ) -> McpServerRequestFuture<'_, McpSamplingResponse> {
        let provider = Arc::clone(&self.provider);
        let model = self.model.clone();
        Box::pin(async move {
            if request.messages.len() > MAX_SAMPLING_MESSAGES {
                return Err(format!(
                    "MCP Sampling 消息数超过上限 {MAX_SAMPLING_MESSAGES}"
                ));
            }
            let total_chars: usize = request
                .messages
                .iter()
                .map(|message| message.content.chars().count())
                .sum();
            if total_chars > MAX_SAMPLING_CHARS {
                return Err(format!("MCP Sampling 输入超过 {MAX_SAMPLING_CHARS} 字符"));
            }
            let mut messages = Vec::with_capacity(request.messages.len() + 1);
            if let Some(system) = request.system_prompt
                && !system.trim().is_empty()
            {
                messages.push(ChatMessage::system(system));
            }
            for message in request.messages {
                if message.role == "assistant" {
                    messages.push(ChatMessage::assistant(Some(message.content), Vec::new()));
                } else {
                    messages.push(ChatMessage::user(message.content));
                }
            }
            let request = ChatRequest {
                model: model.clone(),
                messages,
                tools: Vec::new(),
                structured_output: None,
                prompt_cache: None,
                max_output_tokens: Some(u64::from(
                    request.max_tokens.clamp(1, MAX_SAMPLING_OUTPUT_TOKENS),
                )),
                reasoning_effort: None,
            };
            let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
            let response = provider
                .complete(request, cancel_rx)
                .await
                .map_err(|error| format!("MCP Sampling 模型调用失败：{error}"))?;
            Ok(McpSamplingResponse {
                model,
                text: response.content.unwrap_or_default(),
                stop_reason: response.finish_reason,
            })
        })
    }

    fn elicit(
        &self,
        request: McpElicitationRequest,
    ) -> McpServerRequestFuture<'_, McpElicitationResponse> {
        let broker = self.elicitation.clone();
        Box::pin(async move {
            let Some(broker) = broker else {
                return Ok(McpElicitationResponse {
                    action: McpElicitationAction::Decline,
                    content: None,
                });
            };
            Ok(broker.request(request).await)
        })
    }
}
