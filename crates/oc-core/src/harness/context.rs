//! 上下文组装端口：Fragment Provider、Token 估算与投影。
//!
//! Driver 不再自行拼接系统提示、摘要与对话；所有上下文片段都通过
//! [`ContextFragmentProvider`] 按优先级组装，Token 估算通过
//! [`TokenEstimator`] 注入，便于替换精确 tokenizer。

use std::sync::Arc;

use oc_protocol::{Compaction, MessageNode, MessageRole};

use crate::harness::provider::{ChatMessage, ProviderToolCall, ToolDefinition};

const DEFAULT_CHARS_PER_TOKEN: u64 = 2;
const DEFAULT_MESSAGE_OVERHEAD_TOKENS: u64 = 4;
const SUMMARY_OVERHEAD_TOKENS: u64 = 8;
const COMPACTION_CONTEXT_PREFIX: &str =
    "以下是对更早会话的压缩摘要，请将其视为已确认的历史上下文：\n";

/// Token 估算端口。
pub trait TokenEstimator: Send + Sync {
    /// 估算纯文本 token 数。
    fn estimate_text(&self, text: &str) -> u64;
    /// 估算单条消息（含工具调用）token 数。
    fn estimate_message(&self, message: &MessageNode) -> u64;
    /// 估算工具声明列表 token 数。
    fn estimate_tools(&self, tools: &[ToolDefinition]) -> u64;
}

/// 保守的近似 token 估算器；中英文混合场景按固定字符/token 换算。
#[derive(Debug, Clone, Copy)]
pub struct ApproxTokenEstimator {
    chars_per_token: u64,
    message_overhead_tokens: u64,
}

impl Default for ApproxTokenEstimator {
    fn default() -> Self {
        Self {
            chars_per_token: DEFAULT_CHARS_PER_TOKEN,
            message_overhead_tokens: DEFAULT_MESSAGE_OVERHEAD_TOKENS,
        }
    }
}

impl ApproxTokenEstimator {
    /// 使用自定义字符/token 比例创建估算器。
    pub fn with_chars_per_token(chars_per_token: u64) -> Self {
        Self {
            chars_per_token: chars_per_token.max(1),
            ..Self::default()
        }
    }
}

impl TokenEstimator for ApproxTokenEstimator {
    fn estimate_text(&self, text: &str) -> u64 {
        let chars = u64::try_from(text.chars().count()).unwrap_or(u64::MAX);
        chars.div_ceil(self.chars_per_token)
    }

    fn estimate_message(&self, message: &MessageNode) -> u64 {
        let mut tokens = self
            .estimate_text(&message.content)
            .saturating_add(self.message_overhead_tokens);
        for call in &message.tool_calls {
            tokens = tokens
                .saturating_add(self.estimate_text(&call.id))
                .saturating_add(self.estimate_text(&call.name))
                .saturating_add(self.estimate_text(&call.arguments));
        }
        tokens
    }

    fn estimate_tools(&self, tools: &[ToolDefinition]) -> u64 {
        tools
            .iter()
            .map(|tool| {
                let encoded = serde_json::to_string(tool).unwrap_or_default();
                self.estimate_text(&encoded)
            })
            .sum()
    }
}

/// 一次上下文组装请求。
pub struct ContextRequest<'a> {
    /// 系统提示词。
    pub system_prompt: &'a str,
    /// 会话全部原始消息。
    pub messages: &'a [MessageNode],
    /// 最近一次压缩记录。
    pub compaction: Option<&'a Compaction>,
    /// 暴露给模型的工具声明。
    pub tools: &'a [ToolDefinition],
}

/// 组装后的模型上下文投影。
#[derive(Debug, Clone, PartialEq)]
pub struct ContextProjection {
    /// 投影后的消息序列。
    pub messages: Vec<ChatMessage>,
    /// 当前投影的 token 估算。
    pub estimated_tokens: u64,
}

/// 上下文片段提供者端口；优先级数值越小越靠前。
pub trait ContextFragmentProvider: Send + Sync {
    /// 片段名称，用于诊断。
    fn name(&self) -> &'static str;
    /// 排序优先级。
    fn priority(&self) -> i32;
    /// 根据请求产出片段消息。
    fn provide(&self, request: &ContextRequest<'_>) -> Vec<ChatMessage>;
}

/// 上下文组装端口。
pub trait ContextAssembler: Send + Sync {
    /// 组装当前模型可见上下文。
    fn assemble(&self, request: &ContextRequest<'_>) -> ContextProjection;
    /// 估算当前上下文 token 数。
    fn estimate(&self, request: &ContextRequest<'_>) -> u64;
}

/// 计算最新压缩记录的保留起点索引。
pub(crate) fn compaction_start_index(
    messages: &[MessageNode],
    compaction: Option<&Compaction>,
) -> usize {
    let Some(compaction) = compaction else {
        return 0;
    };
    let Some(first_kept_id) = compaction.first_kept_message_id.as_deref() else {
        return messages.len();
    };
    messages
        .iter()
        .position(|message| message.id == first_kept_id)
        .unwrap_or(0)
}

/// 系统提示片段。
#[derive(Debug, Default)]
pub struct SystemPromptFragment;

impl ContextFragmentProvider for SystemPromptFragment {
    fn name(&self) -> &'static str {
        "system_prompt"
    }

    fn priority(&self) -> i32 {
        0
    }

    fn provide(&self, request: &ContextRequest<'_>) -> Vec<ChatMessage> {
        if request.system_prompt.trim().is_empty() {
            Vec::new()
        } else {
            vec![ChatMessage::system(request.system_prompt)]
        }
    }
}

/// 压缩摘要片段。
#[derive(Debug, Default)]
pub struct CompactionSummaryFragment;

impl ContextFragmentProvider for CompactionSummaryFragment {
    fn name(&self) -> &'static str {
        "compaction_summary"
    }

    fn priority(&self) -> i32 {
        20
    }

    fn provide(&self, request: &ContextRequest<'_>) -> Vec<ChatMessage> {
        request
            .compaction
            .map(|compaction| {
                vec![ChatMessage::system(format!(
                    "{COMPACTION_CONTEXT_PREFIX}{}",
                    compaction.summary
                ))]
            })
            .unwrap_or_default()
    }
}

/// 对话历史片段。
#[derive(Debug, Default)]
pub struct ConversationFragment;

impl ContextFragmentProvider for ConversationFragment {
    fn name(&self) -> &'static str {
        "conversation"
    }

    fn priority(&self) -> i32 {
        30
    }

    fn provide(&self, request: &ContextRequest<'_>) -> Vec<ChatMessage> {
        let start = compaction_start_index(request.messages, request.compaction);
        let mut projected = Vec::new();
        for node in &request.messages[start..] {
            match node.role {
                MessageRole::System => {}
                MessageRole::User => projected.push(ChatMessage::user(node.content.clone())),
                MessageRole::Assistant => {
                    let content = if node.content.is_empty() {
                        None
                    } else {
                        Some(node.content.clone())
                    };
                    let tool_calls = node
                        .tool_calls
                        .iter()
                        .map(|call| ProviderToolCall {
                            id: call.id.clone(),
                            name: call.name.clone(),
                            arguments: call.arguments.clone(),
                        })
                        .collect();
                    projected.push(ChatMessage::assistant(content, tool_calls));
                }
                MessageRole::Tool => projected.push(ChatMessage::tool(
                    node.tool_call_id.clone().unwrap_or_default(),
                    node.content.clone(),
                )),
            }
        }
        projected
    }
}

/// 默认上下文组装器：按优先级组合已注册片段提供者。
pub struct DefaultContextAssembler {
    providers: Vec<Arc<dyn ContextFragmentProvider>>,
    estimator: Arc<dyn TokenEstimator>,
}

impl DefaultContextAssembler {
    /// 使用默认片段提供者创建组装器。
    pub fn builtin(estimator: Arc<dyn TokenEstimator>) -> Self {
        Self {
            providers: vec![
                Arc::new(SystemPromptFragment),
                Arc::new(CompactionSummaryFragment),
                Arc::new(ConversationFragment),
            ],
            estimator,
        }
    }

    /// 使用自定义片段集合创建组装器。
    pub fn new(
        mut providers: Vec<Arc<dyn ContextFragmentProvider>>,
        estimator: Arc<dyn TokenEstimator>,
    ) -> Self {
        providers.sort_by_key(|provider| provider.priority());
        Self {
            providers,
            estimator,
        }
    }

    /// 追加一个片段提供者并保持优先级排序。
    pub fn with_provider(mut self, provider: Arc<dyn ContextFragmentProvider>) -> Self {
        self.providers.push(provider);
        self.providers.sort_by_key(|provider| provider.priority());
        self
    }

    /// 返回注入的 token 估算器。
    pub fn estimator(&self) -> Arc<dyn TokenEstimator> {
        Arc::clone(&self.estimator)
    }
}

impl ContextAssembler for DefaultContextAssembler {
    fn assemble(&self, request: &ContextRequest<'_>) -> ContextProjection {
        let mut messages = Vec::new();
        for provider in &self.providers {
            messages.extend(provider.provide(request));
        }
        let estimated_tokens = self.estimate(request);
        ContextProjection {
            messages,
            estimated_tokens,
        }
    }

    fn estimate(&self, request: &ContextRequest<'_>) -> u64 {
        let mut tokens = self.estimator.estimate_text(request.system_prompt);
        if let Some(compaction) = request.compaction {
            tokens = tokens
                .saturating_add(self.estimator.estimate_text(&compaction.summary))
                .saturating_add(SUMMARY_OVERHEAD_TOKENS);
        }
        let start = compaction_start_index(request.messages, request.compaction);
        for message in &request.messages[start..] {
            tokens = tokens.saturating_add(self.estimator.estimate_message(message));
        }
        tokens.saturating_add(self.estimator.estimate_tools(request.tools))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ApproxTokenEstimator, ContextAssembler, ContextFragmentProvider, ContextRequest,
        DefaultContextAssembler,
    };
    use crate::harness::provider::ChatMessage;
    use oc_protocol::{Compaction, MessageNode, MessageRole};

    fn message(id: &str, role: MessageRole, content: &str) -> MessageNode {
        MessageNode {
            id: id.to_owned(),
            session_id: "session".to_owned(),
            parent_id: None,
            role,
            content: content.to_owned(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            created_at_ms: 0,
        }
    }

    struct SuffixFragment;

    impl ContextFragmentProvider for SuffixFragment {
        fn name(&self) -> &'static str {
            "suffix"
        }
        fn priority(&self) -> i32 {
            99
        }
        fn provide(&self, _request: &ContextRequest<'_>) -> Vec<ChatMessage> {
            vec![ChatMessage::system("尾片段")]
        }
    }

    #[test]
    fn assembler_orders_fragments_and_projects_compaction() {
        let messages = vec![
            message("m1", MessageRole::User, "旧问题"),
            message("m2", MessageRole::Assistant, "旧回答"),
            message("m3", MessageRole::User, "新问题"),
        ];
        let compaction = Compaction {
            summary: "旧摘要".to_owned(),
            first_kept_message_id: Some("m3".to_owned()),
            tokens_before: 10,
            system_snapshot: None,
        };
        let tools = Vec::new();
        let request = ContextRequest {
            system_prompt: "系统",
            messages: &messages,
            compaction: Some(&compaction),
            tools: &tools,
        };
        let estimator = std::sync::Arc::new(ApproxTokenEstimator::default());
        let assembler = DefaultContextAssembler::builtin(std::sync::Arc::clone(&estimator) as _)
            .with_provider(std::sync::Arc::new(SuffixFragment));
        let projection = assembler.assemble(&request);
        assert_eq!(projection.messages.len(), 4);
        assert!(matches!(
            &projection.messages[0],
            ChatMessage { content: Some(content), .. } if content == "系统"
        ));
        assert!(
            projection.messages[1]
                .content
                .as_deref()
                .is_some_and(|content| content.contains("旧摘要"))
        );
        assert_eq!(projection.messages[2].content.as_deref(), Some("新问题"));
        assert_eq!(projection.messages[3].content.as_deref(), Some("尾片段"));
        assert!(projection.estimated_tokens > 0);
        assert_eq!(projection.estimated_tokens, assembler.estimate(&request));
    }
}
