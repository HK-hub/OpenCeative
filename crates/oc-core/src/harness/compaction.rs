//! 上下文压缩端口、切点算法、摘要生成与默认压缩引擎。
//!
//! 压缩只追加 `Compaction` 记录与 `ContextCompacted` 事件（由仓储在同一
//! 事务内写入），不修改原始消息；切点选择、摘要生成与 Token 估算均可替换，
//! 并且不会切断工具调用与工具结果对。

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use oc_protocol::{Compaction, MessageNode, MessageRole};
use serde_json::json;

use crate::domain::repositories::{CompactionRepository, MessageRepository};
use crate::harness::clock::Clock;
use crate::harness::context::{TokenEstimator, compaction_start_index};
use crate::harness::execution::CancelToken;
use crate::harness::provider::{
    ChatMessage, ChatProvider, ChatRequest, ProviderError, TokenUsage, ToolDefinition,
};

const COMPACTION_PROMPT_VERSION: &str = "v1";
const COMPACTION_SYSTEM_PROMPT: &str = "你是会话上下文压缩器。请将较早的对话与工具结果压缩为准确、可继续工作的中文摘要，保留用户目标、已确认决策、修改过的文件、关键命令结果、未解决问题与下一步。不要编造未发生的事实。";
const COMPACTION_PROMPT_HEADER: &str = "已有摘要（若为空表示首次压缩）：\n";
const COMPACTION_TRANSCRIPT_HEADER: &str = "\n\n需要压缩的更早对话：\n";
const COMPACTION_INSTRUCTIONS_HEADER: &str = "\n\n额外压缩指引：\n";
const EMPTY_PREVIOUS_SUMMARY: &str = "无";
const ROLE_SYSTEM: &str = "系统";
const ROLE_USER: &str = "用户";
const ROLE_ASSISTANT: &str = "助手";
const ROLE_TOOL: &str = "工具";
const TOOL_CALL_LINE_PREFIX: &str = "  [工具调用] ";
const TOOL_RESULT_PREFIX: &str = "  [工具结果 ";
const TRUNCATE_SUFFIX: &str = "...";

/// 压缩端口异步结果类型。
pub type CompactionFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 压缩错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CompactionError {
    /// 摘要生成失败。
    #[error("压缩摘要生成失败：{0}")]
    Summary(String),
    /// 摘要为空。
    #[error("压缩模型返回了空摘要")]
    EmptySummary,
    /// 压缩被取消。
    #[error("压缩已取消")]
    Cancelled,
    /// 持久化失败。
    #[error("压缩存储失败：{0}")]
    Store(String),
}

/// 压缩策略参数。
#[derive(Debug, Clone)]
pub struct CompactionPolicy {
    /// 系统提示词，用于计算压缩前 token 估算与写入快照。
    pub system_prompt: String,
    /// 生成摘要使用的模型。
    pub model: String,
    /// 保留最近消息的 token 预算。
    pub keep_recent_tokens: u64,
    /// 传给摘要模型的最大字符数。
    pub max_input_chars: usize,
    /// 当前可用工具定义，用于估算 tokens_before。
    pub tools: Vec<ToolDefinition>,
}

/// 一次压缩请求。
#[derive(Debug, Clone)]
pub struct CompactionRequest {
    /// 目标会话。
    pub session_id: String,
    /// 额外压缩指引。
    pub instructions: Option<String>,
    /// 压缩策略。
    pub policy: CompactionPolicy,
}

/// 压缩结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactionOutcome {
    /// 追加的压缩记录。
    pub compaction: Compaction,
    /// 压缩前上下文 token 估算。
    pub tokens_before: u64,
    /// 摘要生成消耗的用量。
    pub summary_usage: TokenUsage,
}

/// 压缩引擎端口。
pub trait CompactionEngine: Send + Sync {
    /// 压缩指定会话；无需压缩时返回 `Ok(None)`。
    fn compact(
        &self,
        request: CompactionRequest,
        cancel: CancelToken,
    ) -> CompactionFuture<'_, Result<Option<CompactionOutcome>, CompactionError>>;
}

/// 切点选择策略端口。
pub trait CutPointSelector: Send + Sync {
    /// 返回需要保留的最近消息起始索引（`messages[..cut]` 被压缩）。
    fn select(
        &self,
        messages: &[MessageNode],
        keep_recent_tokens: u64,
        estimator: &dyn TokenEstimator,
    ) -> usize;
}

/// 默认切点策略：从最近向前保留 token 预算内的消息，并避免切断工具对。
#[derive(Debug, Default, Clone, Copy)]
pub struct RecentTokenCutPointSelector;

impl CutPointSelector for RecentTokenCutPointSelector {
    fn select(
        &self,
        messages: &[MessageNode],
        keep_recent_tokens: u64,
        estimator: &dyn TokenEstimator,
    ) -> usize {
        if messages.is_empty() {
            return 0;
        }
        let mut kept_tokens = 0u64;
        let mut cut_index = messages.len();
        for (index, message) in messages.iter().enumerate().rev() {
            let tokens = estimator.estimate_message(message);
            if kept_tokens > 0 && kept_tokens.saturating_add(tokens) > keep_recent_tokens {
                break;
            }
            kept_tokens = kept_tokens.saturating_add(tokens);
            cut_index = index;
        }
        if cut_index >= messages.len() {
            cut_index = messages.len().saturating_sub(1);
        }
        // 切在工具结果上时回退到发起该批工具调用的助手消息，保留完整工具对。
        while cut_index > 0
            && matches!(
                messages.get(cut_index).map(|message| message.role),
                Some(MessageRole::Tool)
            )
        {
            cut_index -= 1;
        }
        cut_index
    }
}

/// 摘要输入。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummaryInput {
    /// 摘要模型标识。
    pub model: String,
    /// 已渲染并截断的对话转录文本。
    pub transcript: String,
    /// 额外压缩指引。
    pub instructions: Option<String>,
}

/// 摘要输出。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummaryOutput {
    /// 生成的摘要文本。
    pub summary: String,
    /// 摘要模型用量。
    pub usage: TokenUsage,
    /// 实际使用的模型。
    pub model: String,
}

/// 摘要生成策略端口。
pub trait SummaryGenerator: Send + Sync {
    /// 根据转录文本生成摘要。
    fn summarize(
        &self,
        input: SummaryInput,
        cancel: CancelToken,
    ) -> CompactionFuture<'_, Result<SummaryOutput, CompactionError>>;
}

/// 基于 [`ChatProvider`] 的默认摘要生成器。
pub struct ProviderSummaryGenerator {
    provider: Arc<dyn ChatProvider>,
    system_prompt: String,
}

impl ProviderSummaryGenerator {
    /// 使用模型 Provider 创建摘要生成器。
    pub fn new(provider: Arc<dyn ChatProvider>) -> Self {
        Self {
            provider,
            system_prompt: COMPACTION_SYSTEM_PROMPT.to_owned(),
        }
    }

    /// 覆盖摘要系统提示词。
    pub fn with_system_prompt(mut self, prompt: impl Into<String>) -> Self {
        self.system_prompt = prompt.into();
        self
    }
}

impl SummaryGenerator for ProviderSummaryGenerator {
    fn summarize(
        &self,
        input: SummaryInput,
        cancel: CancelToken,
    ) -> CompactionFuture<'_, Result<SummaryOutput, CompactionError>> {
        Box::pin(async move {
            let mut user_content = input.transcript;
            if let Some(instructions) = &input.instructions
                && !instructions.trim().is_empty()
            {
                user_content.push_str(COMPACTION_INSTRUCTIONS_HEADER);
                user_content.push_str(instructions);
            }
            let request = ChatRequest {
                model: input.model.clone(),
                messages: vec![
                    ChatMessage::system(self.system_prompt.clone()),
                    ChatMessage::user(user_content),
                ],
                tools: Vec::new(),
            };
            let response = self
                .provider
                .complete(request, cancel)
                .await
                .map_err(|error| match error {
                    ProviderError::Cancelled => CompactionError::Cancelled,
                    other => CompactionError::Summary(other.to_string()),
                })?;
            let summary = response.content.unwrap_or_default().trim().to_owned();
            if summary.is_empty() {
                return Err(CompactionError::EmptySummary);
            }
            Ok(SummaryOutput {
                summary,
                usage: response.usage,
                model: input.model,
            })
        })
    }
}

/// 默认压缩引擎：读取消息 → 选择切点 → 生成摘要 → 追加压缩记录。
pub struct DefaultCompactionEngine {
    messages: Arc<dyn MessageRepository>,
    compactions: Arc<dyn CompactionRepository>,
    estimator: Arc<dyn TokenEstimator>,
    cut_selector: Arc<dyn CutPointSelector>,
    summary_generator: Arc<dyn SummaryGenerator>,
    clock: Arc<dyn Clock>,
}

impl DefaultCompactionEngine {
    /// 组合全部策略与仓储依赖。
    pub fn new(
        messages: Arc<dyn MessageRepository>,
        compactions: Arc<dyn CompactionRepository>,
        estimator: Arc<dyn TokenEstimator>,
        cut_selector: Arc<dyn CutPointSelector>,
        summary_generator: Arc<dyn SummaryGenerator>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            messages,
            compactions,
            estimator,
            cut_selector,
            summary_generator,
            clock,
        }
    }
}

impl CompactionEngine for DefaultCompactionEngine {
    fn compact(
        &self,
        request: CompactionRequest,
        cancel: CancelToken,
    ) -> CompactionFuture<'_, Result<Option<CompactionOutcome>, CompactionError>> {
        Box::pin(async move {
            if *cancel.borrow() {
                return Err(CompactionError::Cancelled);
            }
            let messages = self
                .messages
                .list_messages(&request.session_id)
                .await
                .map_err(|error| CompactionError::Store(error.to_string()))?;
            if messages.len() <= 1 {
                return Ok(None);
            }
            let previous = self
                .compactions
                .latest_compaction(&request.session_id)
                .await
                .map_err(|error| CompactionError::Store(error.to_string()))?;
            let cut_index = self.cut_selector.select(
                &messages,
                request.policy.keep_recent_tokens,
                self.estimator.as_ref(),
            );
            if cut_index == 0 || cut_index >= messages.len() {
                return Ok(None);
            }

            let mut tokens_before = self.estimator.estimate_text(&request.policy.system_prompt);
            if let Some(previous) = &previous {
                tokens_before = tokens_before
                    .saturating_add(self.estimator.estimate_text(&previous.summary))
                    .saturating_add(8);
            }
            let start = compaction_start_index(&messages, previous.as_ref());
            for message in &messages[start..] {
                tokens_before =
                    tokens_before.saturating_add(self.estimator.estimate_message(message));
            }
            tokens_before =
                tokens_before.saturating_add(self.estimator.estimate_tools(&request.policy.tools));

            let transcript = render_transcript(
                &messages[..cut_index],
                previous.as_ref(),
                request.policy.max_input_chars,
            );
            let summary_output = self
                .summary_generator
                .summarize(
                    SummaryInput {
                        model: request.policy.model.clone(),
                        transcript,
                        instructions: request.instructions.clone(),
                    },
                    cancel,
                )
                .await?;
            let now = self.clock.now_ms();
            let snapshot = json!({
                "system_prompt": request.policy.system_prompt,
                "model": summary_output.model,
                "prompt_version": COMPACTION_PROMPT_VERSION,
                "usage": {
                    "input_tokens": summary_output.usage.input_tokens,
                    "output_tokens": summary_output.usage.output_tokens,
                },
                "created_at_ms": now,
            });
            let compaction = Compaction {
                summary: summary_output.summary,
                first_kept_message_id: Some(messages[cut_index].id.clone()),
                tokens_before,
                system_snapshot: Some(snapshot),
            };
            self.compactions
                .append_compaction(&request.session_id, compaction.clone())
                .await
                .map_err(|error| CompactionError::Store(error.to_string()))?;
            Ok(Some(CompactionOutcome {
                compaction,
                tokens_before,
                summary_usage: summary_output.usage,
            }))
        })
    }
}

fn render_transcript(
    messages: &[MessageNode],
    previous: Option<&Compaction>,
    max_chars: usize,
) -> String {
    let mut transcript = String::new();
    transcript.push_str(COMPACTION_PROMPT_HEADER);
    transcript.push_str(
        previous
            .map(|compaction| compaction.summary.as_str())
            .unwrap_or(EMPTY_PREVIOUS_SUMMARY),
    );
    transcript.push_str(COMPACTION_TRANSCRIPT_HEADER);
    for message in messages {
        let role = match message.role {
            MessageRole::System => ROLE_SYSTEM,
            MessageRole::User => ROLE_USER,
            MessageRole::Assistant => ROLE_ASSISTANT,
            MessageRole::Tool => ROLE_TOOL,
        };
        transcript.push_str(role);
        if let Some(tool_call_id) = &message.tool_call_id {
            transcript.push_str(TOOL_RESULT_PREFIX);
            transcript.push_str(tool_call_id);
            transcript.push(']');
        }
        transcript.push('：');
        transcript.push_str(&message.content);
        for call in &message.tool_calls {
            transcript.push('\n');
            transcript.push_str(TOOL_CALL_LINE_PREFIX);
            transcript.push_str(&call.id);
            transcript.push(' ');
            transcript.push_str(&call.name);
            transcript.push(' ');
            transcript.push_str(&call.arguments);
        }
        transcript.push('\n');
    }
    truncate_chars(&transcript, max_chars)
}

fn truncate_chars(value: &str, limit: usize) -> String {
    if value.chars().count() <= limit {
        return value.to_owned();
    }
    let mut truncated: String = value.chars().take(limit).collect();
    truncated.push_str(TRUNCATE_SUFFIX);
    truncated
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use oc_protocol::{Compaction, MessageNode, MessageRole, ToolCallSpec};

    use super::{
        CompactionEngine, CompactionPolicy, CompactionRequest, CutPointSelector,
        DefaultCompactionEngine, ProviderSummaryGenerator, RecentTokenCutPointSelector,
        SummaryGenerator, SummaryInput, SummaryOutput,
    };
    use crate::domain::error::StoreError;
    use crate::domain::repositories::{CompactionRepository, MessageRepository, RepoFuture};
    use crate::harness::clock::ManualClock;
    use crate::harness::context::{ApproxTokenEstimator, TokenEstimator};
    use crate::harness::provider::{ChatResponse, MockProvider};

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

    #[test]
    fn cut_point_keeps_recent_budget_and_never_splits_tool_pairs() {
        let estimator = ApproxTokenEstimator::default();
        let selector = RecentTokenCutPointSelector;
        let messages = vec![
            message("m1", MessageRole::User, &"旧".repeat(200)),
            message("m2", MessageRole::Assistant, &"旧".repeat(200)),
            message("m3", MessageRole::User, "新"),
            message("m4", MessageRole::Assistant, "好"),
        ];
        assert_eq!(selector.select(&messages, 20, &estimator), 2);

        let mut with_call = message("call", MessageRole::Assistant, "");
        with_call.tool_calls.push(ToolCallSpec {
            id: "t1".to_owned(),
            name: "read_file".to_owned(),
            arguments: "{}".to_owned(),
        });
        let mut tool_result = message("result", MessageRole::Tool, "内容");
        tool_result.tool_call_id = Some("t1".to_owned());
        let messages = vec![
            message("u1", MessageRole::User, &"长".repeat(400)),
            with_call,
            tool_result,
            message("u2", MessageRole::User, "短"),
        ];
        // keep_recent_tokens 只够 u2 时，若切在 Tool 上必须回退到 Assistant。
        let cut = selector.select(&messages, 10, &estimator);
        assert_eq!(cut, 1);
    }

    struct InMemoryHistory {
        messages: Vec<MessageNode>,
        compaction: Option<Compaction>,
    }

    impl MessageRepository for InMemoryHistory {
        fn append_message(
            &self,
            _session_id: &str,
            _role: MessageRole,
            _content: String,
            _tool_calls: Vec<ToolCallSpec>,
            _tool_call_id: Option<String>,
        ) -> RepoFuture<'_, Result<MessageNode, StoreError>> {
            Box::pin(async { Err(StoreError::Unavailable("not used".to_owned())) })
        }

        fn list_messages(
            &self,
            _session_id: &str,
        ) -> RepoFuture<'_, Result<Vec<MessageNode>, StoreError>> {
            let messages = self.messages.clone();
            Box::pin(async move { Ok(messages) })
        }
    }

    impl CompactionRepository for InMemoryHistory {
        fn append_compaction(
            &self,
            _session_id: &str,
            _compaction: Compaction,
        ) -> RepoFuture<'_, Result<(), StoreError>> {
            Box::pin(async { Ok(()) })
        }

        fn latest_compaction(
            &self,
            _session_id: &str,
        ) -> RepoFuture<'_, Result<Option<Compaction>, StoreError>> {
            let compaction = self.compaction.clone();
            Box::pin(async move { Ok(compaction) })
        }
    }

    struct FixedSummary;

    impl SummaryGenerator for FixedSummary {
        fn summarize(
            &self,
            input: SummaryInput,
            _cancel: crate::harness::execution::CancelToken,
        ) -> super::CompactionFuture<'_, Result<SummaryOutput, super::CompactionError>> {
            Box::pin(async move {
                assert!(input.transcript.contains("旧"));
                Ok(SummaryOutput {
                    summary: "压缩摘要".to_owned(),
                    usage: Default::default(),
                    model: input.model,
                })
            })
        }
    }

    #[tokio::test]
    async fn engine_appends_compaction_with_metadata_and_usage() {
        let history = Arc::new(InMemoryHistory {
            messages: vec![
                message("m1", MessageRole::User, &"旧".repeat(200)),
                message("m2", MessageRole::Assistant, &"旧".repeat(200)),
                message("m3", MessageRole::User, "新"),
            ],
            compaction: None,
        });
        let engine = DefaultCompactionEngine::new(
            Arc::clone(&history) as Arc<dyn MessageRepository>,
            Arc::clone(&history) as Arc<dyn CompactionRepository>,
            Arc::new(ApproxTokenEstimator::default()),
            Arc::new(RecentTokenCutPointSelector),
            Arc::new(FixedSummary),
            Arc::new(ManualClock::new(123)),
        );
        let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
        let outcome = engine
            .compact(
                CompactionRequest {
                    session_id: "session".to_owned(),
                    instructions: Some("保留关键决策".to_owned()),
                    policy: CompactionPolicy {
                        system_prompt: "系统".to_owned(),
                        model: "mock".to_owned(),
                        keep_recent_tokens: 20,
                        max_input_chars: 64 * 1024,
                        tools: Vec::new(),
                    },
                },
                cancel_rx,
            )
            .await
            .expect("压缩成功")
            .expect("存在压缩结果");
        assert_eq!(outcome.compaction.summary, "压缩摘要");
        assert_eq!(
            outcome.compaction.first_kept_message_id.as_deref(),
            Some("m3")
        );
        assert!(outcome.compaction.system_snapshot.is_some());
    }

    #[tokio::test]
    async fn provider_summary_generator_maps_empty_summary_to_error() {
        let provider = Arc::new(MockProvider::new(vec![ChatResponse {
            content: Some("   ".to_owned()),
            tool_calls: Vec::new(),
            usage: Default::default(),
        }]));
        let generator = ProviderSummaryGenerator::new(provider);
        let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
        let error = generator
            .summarize(
                SummaryInput {
                    model: "mock".to_owned(),
                    transcript: "对话".to_owned(),
                    instructions: None,
                },
                cancel_rx,
            )
            .await
            .expect_err("空摘要必须报错");
        assert!(matches!(error, super::CompactionError::EmptySummary));
    }

    #[test]
    fn token_estimator_counts_messages_and_tools() {
        let estimator = ApproxTokenEstimator::default();
        assert_eq!(estimator.estimate_text("你好"), 1);
        assert!(estimator.estimate_message(&message("m", MessageRole::User, "你好")) >= 5);
        assert_eq!(estimator.estimate_tools(&[]), 0);
    }
}
