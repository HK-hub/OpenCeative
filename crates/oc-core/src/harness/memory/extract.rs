//! Turn 后记忆自动提炼端口与 Provider 实现。

use std::sync::Arc;
use std::time::Instant;

use oc_protocol::MessageNode;
use serde::Deserialize;
use serde_json::json;

use crate::harness::execution::CancelToken;
use crate::harness::memory::{
    MemoryDraft, MemoryError, MemoryFuture, MemoryKind, MemoryScope, MemorySource, MemoryTrust,
    redact_secrets,
};
use crate::harness::provider::{
    ChatMessage, ChatProvider, ChatRequest, StructuredOutputSpec, TokenUsage,
};

const MAX_TRANSCRIPT_MESSAGES: usize = 24;
const MAX_MESSAGE_CHARS: usize = 2_000;
const MAX_DRAFT_CHARS: usize = 2_000;
const MAX_DRAFTS: usize = 8;
const EXTRACTION_MAX_OUTPUT_TOKENS: u64 = 1_200;

const EXTRACTION_SYSTEM_PROMPT: &str = r#"你负责从对话中提炼可跨会话复用的长期记忆。
只输出 JSON：{"memories":[{"kind":"fact|preference|decision|procedure","content":"...","importance":1}]}
规则：仅记录用户明确表达或已确认的稳定事实/偏好/决策/流程；不要记录临时进度、密钥、Token、Cookie 或猜测；最多 5 条。"#;

/// 自动提炼输入。
pub struct MemoryExtractionInput<'a> {
    /// 当前会话。
    pub session_id: &'a str,
    /// 项目作用域标识（通常为工作目录）。
    pub project_scope_id: &'a str,
    /// 提炼使用的模型。
    pub model: &'a str,
    /// 对话消息快照。
    pub messages: &'a [MessageNode],
    /// 取消信号。
    pub cancel: CancelToken,
}

/// 自动提炼输出。
pub struct MemoryExtractionOutcome {
    /// 待写入的脱敏草稿。
    pub drafts: Vec<MemoryDraft>,
    /// 模型用量（用于账单记录）。
    pub usage: TokenUsage,
    /// 实际使用的模型。
    pub model: String,
    /// 调用耗时（毫秒）。
    pub latency_ms: u64,
}

/// Turn 后记忆提炼端口。
pub trait MemoryExtractor: Send + Sync {
    /// 提炼长期记忆草稿；失败由调用方降级记录，不影响 turn 完成。
    fn extract<'a>(
        &'a self,
        input: MemoryExtractionInput<'a>,
    ) -> MemoryFuture<'a, Result<MemoryExtractionOutcome, MemoryError>>;
}

/// 基于当前 ChatProvider 的轻量提炼器。
pub struct ProviderMemoryExtractor {
    provider: Arc<dyn ChatProvider>,
}

impl ProviderMemoryExtractor {
    /// 创建提炼器。
    pub fn new(provider: Arc<dyn ChatProvider>) -> Self {
        Self { provider }
    }
}

impl MemoryExtractor for ProviderMemoryExtractor {
    fn extract<'a>(
        &'a self,
        input: MemoryExtractionInput<'a>,
    ) -> MemoryFuture<'a, Result<MemoryExtractionOutcome, MemoryError>> {
        Box::pin(async move {
            let transcript = render_transcript(input.messages);
            if transcript.trim().is_empty() {
                return Ok(empty_outcome(input.model));
            }
            let spec = StructuredOutputSpec::strict("memory_extraction", schema());
            let request = ChatRequest {
                model: input.model.to_owned(),
                messages: vec![
                    ChatMessage::system(EXTRACTION_SYSTEM_PROMPT),
                    ChatMessage::user(transcript),
                ],
                tools: Vec::new(),
                structured_output: Some(spec),
                prompt_cache: None,
                max_output_tokens: Some(EXTRACTION_MAX_OUTPUT_TOKENS),
                reasoning_effort: None,
            };
            let started = Instant::now();
            let response = self
                .provider
                .complete(request, input.cancel)
                .await
                .map_err(|error| {
                    MemoryError::Embedding(format!("记忆提炼模型调用失败：{error}"))
                })?;
            let drafts = parse_drafts(
                response.structured_output.as_ref(),
                response.content.as_deref(),
                input.session_id,
                input.project_scope_id,
            );
            Ok(MemoryExtractionOutcome {
                drafts,
                usage: response.usage,
                model: input.model.to_owned(),
                latency_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            })
        })
    }
}

fn empty_outcome(model: &str) -> MemoryExtractionOutcome {
    MemoryExtractionOutcome {
        drafts: Vec::new(),
        usage: TokenUsage::default(),
        model: model.to_owned(),
        latency_ms: 0,
    }
}

fn schema() -> serde_json::Value {
    json!({
        "type": "object",
        "properties": {
            "memories": {
                "type": "array",
                "maxItems": MAX_DRAFTS,
                "items": {
                    "type": "object",
                    "properties": {
                        "kind": {"type": "string", "enum": ["fact", "preference", "decision", "procedure"]},
                        "content": {"type": "string", "minLength": 1, "maxLength": MAX_DRAFT_CHARS},
                        "importance": {"type": "integer", "minimum": 1, "maximum": 5}
                    },
                    "required": ["kind", "content", "importance"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["memories"],
        "additionalProperties": false
    })
}

fn render_transcript(messages: &[MessageNode]) -> String {
    let start = messages.len().saturating_sub(MAX_TRANSCRIPT_MESSAGES);
    let mut rendered = String::new();
    for message in &messages[start..] {
        let role = match message.role {
            oc_protocol::MessageRole::User => "user",
            oc_protocol::MessageRole::Assistant => "assistant",
            oc_protocol::MessageRole::Tool => "tool",
            oc_protocol::MessageRole::System => continue,
        };
        rendered.push_str(role);
        rendered.push_str(": ");
        rendered.push_str(&truncate(&message.content, MAX_MESSAGE_CHARS));
        rendered.push('\n');
    }
    rendered
}

#[derive(Debug, Deserialize)]
struct RawExtraction {
    memories: Vec<RawMemory>,
}

#[derive(Debug, Deserialize)]
struct RawMemory {
    kind: String,
    content: String,
    importance: u8,
}

fn parse_drafts(
    structured: Option<&serde_json::Value>,
    text: Option<&str>,
    session_id: &str,
    project_scope_id: &str,
) -> Vec<MemoryDraft> {
    let value = match structured {
        Some(value) => value.clone(),
        None => match text.and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok()) {
            Some(value) => value,
            None => return Vec::new(),
        },
    };
    let Ok(raw) = serde_json::from_value::<RawExtraction>(value) else {
        return Vec::new();
    };
    let mut drafts = Vec::new();
    for memory in raw.memories {
        let Some(kind) = MemoryKind::parse(memory.kind.trim()) else {
            continue;
        };
        let cleaned = redact_secrets(&truncate(memory.content.trim(), MAX_DRAFT_CHARS));
        if cleaned.is_empty()
            || drafts
                .iter()
                .any(|draft: &MemoryDraft| draft.content == cleaned)
        {
            continue;
        }
        drafts.push(MemoryDraft {
            scope: MemoryScope::Project,
            scope_id: project_scope_id.to_owned(),
            kind,
            content: cleaned,
            importance: memory.importance.clamp(1, 5),
            pinned: false,
            source: MemorySource::Auto,
            trust: MemoryTrust::Inferred,
            session_id: Some(session_id.to_owned()),
        });
        if drafts.len() >= MAX_DRAFTS {
            break;
        }
    }
    drafts
}

fn truncate(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    text.chars().take(limit).collect()
}
