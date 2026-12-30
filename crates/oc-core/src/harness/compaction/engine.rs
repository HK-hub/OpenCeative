//! 默认压缩引擎：读取消息、选择切点、生成摘要并追加压缩记录。

use std::sync::Arc;

use oc_protocol::Compaction;
use serde_json::json;

use crate::constants::event_payload;
use crate::domain::repositories::{CompactionRepository, MessageRepository};
use crate::harness::clock::Clock;
use crate::harness::context::{TokenEstimator, compaction_start_index};
use crate::harness::execution::CancelToken;

use super::cut_point::CutPointSelector;
use super::summary::{SummaryGenerator, SummaryInput, SummaryOutput};
use super::transcript::{COMPACTION_PROMPT_VERSION, render_transcript};
use super::types::{
    CompactionEngine, CompactionError, CompactionFuture, CompactionOutcome, CompactionRequest,
};

const SNAPSHOT_SYSTEM_PROMPT: &str = "system_prompt";
const SNAPSHOT_MODEL: &str = "model";
const SNAPSHOT_PROMPT_VERSION: &str = "prompt_version";
const SNAPSHOT_USAGE: &str = "usage";
const SNAPSHOT_INPUT_TOKENS: &str = "input_tokens";
const SNAPSHOT_OUTPUT_TOKENS: &str = "output_tokens";
const SNAPSHOT_CACHE_READ_TOKENS: &str = "cache_read_tokens";
const SNAPSHOT_CACHE_WRITE_TOKENS: &str = "cache_write_tokens";
const SNAPSHOT_CREATED_AT_MS: &str = "created_at_ms";

/// 默认压缩引擎：读取消息 → 选择切点 → 生成摘要 → 追加压缩记录。
pub struct DefaultCompactionEngine {
    messages: Arc<dyn MessageRepository>,
    compactions: Arc<dyn CompactionRepository>,
    estimator: Arc<dyn TokenEstimator>,
    cut_selector: Arc<dyn CutPointSelector>,
    summary_generator: Arc<dyn SummaryGenerator>,
    clock: Arc<dyn Clock>,
}

/// 默认压缩引擎的装配依赖。
pub struct CompactionEngineDeps {
    /// 消息仓储。
    pub messages: Arc<dyn MessageRepository>,
    /// 压缩记录仓储。
    pub compactions: Arc<dyn CompactionRepository>,
    /// Token 估算器。
    pub estimator: Arc<dyn TokenEstimator>,
    /// 切点选择策略。
    pub cut_selector: Arc<dyn CutPointSelector>,
    /// 摘要生成策略。
    pub summary_generator: Arc<dyn SummaryGenerator>,
    /// 时钟。
    pub clock: Arc<dyn Clock>,
}

impl DefaultCompactionEngine {
    /// 使用装配依赖创建默认压缩引擎。
    pub fn new(deps: CompactionEngineDeps) -> Self {
        let CompactionEngineDeps {
            messages,
            compactions,
            estimator,
            cut_selector,
            summary_generator,
            clock,
        } = deps;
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
            let Some(prepared) = self.prepare(&request).await? else {
                return Ok(None);
            };
            let summary_output = self
                .summarize(&request, prepared.transcript, cancel)
                .await?;
            let summary_usage = summary_output.usage;
            let compaction = self.build_compaction(
                &request,
                &prepared.first_kept_message_id,
                prepared.tokens_before,
                summary_output,
            );
            self.persist(&request.session_id, &compaction).await?;
            Ok(Some(CompactionOutcome {
                compaction,
                tokens_before: prepared.tokens_before,
                summary_usage,
            }))
        })
    }
}

impl DefaultCompactionEngine {
    async fn prepare(
        &self,
        request: &CompactionRequest,
    ) -> Result<Option<PreparedCompaction>, CompactionError> {
        let messages = self
            .messages
            .list_messages(&request.session_id)
            .await
            .map_err(|error| CompactionError::Store(error.to_string()))?;
        if messages.len() <= 1 {
            return Ok(None);
        }
        let active_head = messages.last().map(|message| message.id.clone());
        let previous = match active_head.as_deref() {
            Some(head) => self
                .compactions
                .latest_for_head(&request.session_id, Some(head))
                .await
                .map_err(|error| CompactionError::Store(error.to_string()))?,
            None => None,
        };
        let cut_index = self.cut_selector.select(
            &messages,
            request.policy.keep_recent_tokens,
            self.estimator.as_ref(),
        );
        if cut_index == 0 || cut_index >= messages.len() {
            return Ok(None);
        }
        let start_index = compaction_start_index(&messages, previous.as_ref());
        if start_index >= cut_index {
            return Ok(None);
        }
        let tokens_before = self.estimate_tokens_before(request, &messages, previous.as_ref());
        let transcript = render_transcript(
            &messages[start_index..cut_index],
            previous.as_ref(),
            request.policy.max_input_chars,
        );
        Ok(Some(PreparedCompaction {
            first_kept_message_id: messages[cut_index].id.clone(),
            tokens_before,
            transcript,
        }))
    }

    async fn summarize(
        &self,
        request: &CompactionRequest,
        transcript: String,
        cancel: CancelToken,
    ) -> Result<SummaryOutput, CompactionError> {
        self.summary_generator
            .summarize(
                SummaryInput {
                    model: request.policy.model.clone(),
                    transcript,
                    instructions: request.instructions.clone(),
                },
                cancel,
            )
            .await
    }

    async fn persist(
        &self,
        session_id: &str,
        compaction: &Compaction,
    ) -> Result<(), CompactionError> {
        self.compactions
            .append_compaction(session_id, compaction.clone())
            .await
            .map_err(|error| CompactionError::Store(error.to_string()))
    }

    fn estimate_tokens_before(
        &self,
        request: &CompactionRequest,
        messages: &[oc_protocol::MessageNode],
        previous: Option<&Compaction>,
    ) -> u64 {
        let mut tokens = self.estimator.estimate_text(&request.policy.system_prompt);
        if let Some(previous) = previous {
            tokens = tokens
                .saturating_add(self.estimator.estimate_text(&previous.summary))
                .saturating_add(8);
        }
        let start = compaction_start_index(messages, previous);
        for message in &messages[start..] {
            tokens = tokens.saturating_add(self.estimator.estimate_message(message));
        }
        tokens.saturating_add(self.estimator.estimate_tools(&request.policy.tools))
    }

    fn build_compaction(
        &self,
        request: &CompactionRequest,
        first_kept_message_id: &str,
        tokens_before: u64,
        summary_output: super::summary::SummaryOutput,
    ) -> Compaction {
        let now = self.clock.now_ms();
        let snapshot = json!({
            event_payload::COMPACTION_TRIGGER: request.reason.as_str(),
            SNAPSHOT_SYSTEM_PROMPT: request.policy.system_prompt,
            SNAPSHOT_MODEL: summary_output.model,
            SNAPSHOT_PROMPT_VERSION: COMPACTION_PROMPT_VERSION,
            SNAPSHOT_USAGE: {
                SNAPSHOT_INPUT_TOKENS: summary_output.usage.input_tokens,
                SNAPSHOT_OUTPUT_TOKENS: summary_output.usage.output_tokens,
                SNAPSHOT_CACHE_READ_TOKENS: summary_output.usage.cache_read_tokens,
                SNAPSHOT_CACHE_WRITE_TOKENS: summary_output.usage.cache_write_tokens,
            },
            SNAPSHOT_CREATED_AT_MS: now,
        });
        Compaction {
            summary: summary_output.summary,
            first_kept_message_id: Some(first_kept_message_id.to_owned()),
            tokens_before,
            system_snapshot: Some(snapshot),
        }
    }
}

struct PreparedCompaction {
    first_kept_message_id: String,
    tokens_before: u64,
    transcript: String,
}
