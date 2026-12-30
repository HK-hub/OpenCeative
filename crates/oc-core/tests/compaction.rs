//! 验证压缩切点、摘要生成、引擎元数据与 Token 估算。

use std::sync::Arc;
use std::sync::Mutex;

use oc_core::StoreError;
use oc_core::domain::models::MessageDraft;
use oc_core::domain::repositories::{CompactionRepository, MessageRepository, RepoFuture};
use oc_core::harness::ChatResponse;
use oc_core::harness::{
    CompactionEngine, CompactionEngineDeps, CompactionPolicy, CompactionReason, CompactionRequest,
    CutPointSelector, DefaultCompactionEngine, ManualClock, MockProvider, ProviderSummaryGenerator,
    RecentTokenCutPointSelector, SummaryGenerator, SummaryInput, SummaryOutput,
    TiktokenTokenEstimator, TokenEstimator,
};
use oc_protocol::{Compaction, MessageNode, MessageRole, ToolCallSpec};

fn message(id: &str, role: MessageRole, content: &str) -> MessageNode {
    MessageNode {
        attachments: Vec::new(),
        id: id.to_owned(),
        session_id: "session".to_owned(),
        parent_id: None,
        role,
        content: content.to_owned(),
        reasoning: Vec::new(),
        tool_calls: Vec::new(),
        tool_call_id: None,
        created_at_ms: 0,
    }
}

#[test]
fn cut_point_keeps_recent_budget_and_never_splits_tool_pairs() {
    let estimator = TiktokenTokenEstimator::new();
    let selector = RecentTokenCutPointSelector;
    let messages = vec![
        message("m1", MessageRole::User, &"旧".repeat(200)),
        message("m2", MessageRole::Assistant, &"旧".repeat(200)),
        message("m3", MessageRole::User, "新"),
        message("m4", MessageRole::Assistant, "好"),
    ];
    let recent_budget =
        estimator.estimate_message(&messages[2]) + estimator.estimate_message(&messages[3]);
    assert_eq!(selector.select(&messages, recent_budget, &estimator), 2);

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
    // keep_recent_tokens 只够 u2 与工具结果时，切在 Tool 上必须回退到 Assistant。
    let recent_budget =
        estimator.estimate_message(&messages[2]) + estimator.estimate_message(&messages[3]);
    let cut = selector.select(&messages, recent_budget, &estimator);
    assert_eq!(cut, 1);
}

struct InMemoryHistory {
    messages: Vec<MessageNode>,
    compaction: Option<Compaction>,
}

impl MessageRepository for InMemoryHistory {
    fn append_message(
        &self,
        _draft: MessageDraft,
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

    fn active_head_message_id(
        &self,
        _session_id: &str,
    ) -> RepoFuture<'_, Result<Option<String>, StoreError>> {
        let head = self.messages.last().map(|message| message.id.clone());
        Box::pin(async move { Ok(head) })
    }

    fn set_active_head(
        &self,
        _session_id: &str,
        _head_message_id: Option<&str>,
        _now_ms: u64,
    ) -> RepoFuture<'_, Result<(), StoreError>> {
        Box::pin(async { Ok(()) })
    }

    fn ancestor_chain_ids(
        &self,
        _session_id: &str,
        head_message_id: Option<&str>,
    ) -> RepoFuture<'_, Result<Vec<String>, StoreError>> {
        let head = head_message_id.map(str::to_owned);
        let messages = self.messages.clone();
        Box::pin(async move {
            let Some(head) = head else {
                return Ok(Vec::new());
            };
            let Some(index) = messages.iter().position(|message| message.id == head) else {
                return Ok(Vec::new());
            };
            Ok(messages[..=index]
                .iter()
                .map(|message| message.id.clone())
                .collect())
        })
    }

    fn is_ancestor(
        &self,
        _session_id: &str,
        ancestor_id: &str,
        descendant_id: &str,
    ) -> RepoFuture<'_, Result<bool, StoreError>> {
        let messages = self.messages.clone();
        let ancestor = ancestor_id.to_owned();
        let descendant = descendant_id.to_owned();
        Box::pin(async move {
            let Some(descendant_index) =
                messages.iter().position(|message| message.id == descendant)
            else {
                return Ok(false);
            };
            Ok(messages[..=descendant_index]
                .iter()
                .any(|message| message.id == ancestor))
        })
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

    fn latest_for_head(
        &self,
        _session_id: &str,
        _active_head_message_id: Option<&str>,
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
        _cancel: oc_core::harness::CancelToken,
    ) -> oc_core::harness::compaction::CompactionFuture<
        '_,
        Result<SummaryOutput, oc_core::harness::compaction::CompactionError>,
    > {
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

struct CapturingSummary {
    transcript: Arc<Mutex<String>>,
}

impl SummaryGenerator for CapturingSummary {
    fn summarize(
        &self,
        input: SummaryInput,
        _cancel: oc_core::harness::CancelToken,
    ) -> oc_core::harness::compaction::CompactionFuture<
        '_,
        Result<SummaryOutput, oc_core::harness::compaction::CompactionError>,
    > {
        Box::pin(async move {
            *self
                .transcript
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = input.transcript.clone();
            Ok(SummaryOutput {
                summary: "更新后的摘要".to_owned(),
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
    let engine = DefaultCompactionEngine::new(CompactionEngineDeps {
        messages: Arc::clone(&history) as Arc<dyn MessageRepository>,
        compactions: Arc::clone(&history) as Arc<dyn CompactionRepository>,
        estimator: Arc::new(TiktokenTokenEstimator::new()),
        cut_selector: Arc::new(RecentTokenCutPointSelector),
        summary_generator: Arc::new(FixedSummary),
        clock: Arc::new(ManualClock::new(123)),
    });
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let outcome = engine
        .compact(
            CompactionRequest {
                session_id: "session".to_owned(),
                reason: CompactionReason::Manual,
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
    let snapshot = outcome.compaction.system_snapshot.expect("包含快照");
    assert_eq!(snapshot["trigger"], "manual");
}

#[tokio::test]
async fn repeated_compaction_summarizes_only_messages_after_previous_boundary() {
    let messages = vec![
        message("m1", MessageRole::User, "更早问题"),
        message("m2", MessageRole::Assistant, "更早回答"),
        message("m3", MessageRole::User, "保留一"),
        message("m4", MessageRole::User, "最近"),
    ];
    let estimator = TiktokenTokenEstimator::new();
    let keep_recent_tokens = estimator.estimate_message(&messages[3]);
    let previous = Compaction {
        summary: "旧摘要".to_owned(),
        first_kept_message_id: Some("m3".to_owned()),
        tokens_before: 10,
        system_snapshot: None,
    };
    let history = Arc::new(InMemoryHistory {
        messages,
        compaction: Some(previous),
    });
    let transcript = Arc::new(Mutex::new(String::new()));
    let engine = DefaultCompactionEngine::new(CompactionEngineDeps {
        messages: Arc::clone(&history) as Arc<dyn MessageRepository>,
        compactions: Arc::clone(&history) as Arc<dyn CompactionRepository>,
        estimator: Arc::new(estimator),
        cut_selector: Arc::new(RecentTokenCutPointSelector),
        summary_generator: Arc::new(CapturingSummary {
            transcript: Arc::clone(&transcript),
        }),
        clock: Arc::new(ManualClock::new(123)),
    });
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let outcome = engine
        .compact(
            CompactionRequest {
                session_id: "session".to_owned(),
                reason: CompactionReason::OverflowRecovery,
                instructions: None,
                policy: CompactionPolicy {
                    system_prompt: "系统".to_owned(),
                    model: "mock".to_owned(),
                    keep_recent_tokens,
                    max_input_chars: 8_000,
                    tools: Vec::new(),
                },
            },
            cancel_rx,
        )
        .await
        .expect("二次压缩成功")
        .expect("存在新压缩结果");
    assert_eq!(outcome.compaction.summary, "更新后的摘要");
    let captured = transcript
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    assert!(captured.contains("旧摘要"));
    assert!(captured.contains("保留一"));
    assert!(!captured.contains("更早问题"));
}

#[tokio::test]
async fn provider_summary_generator_maps_empty_summary_to_error() {
    let provider = Arc::new(MockProvider::new(vec![ChatResponse {
        content: Some("   ".to_owned()),
        reasoning: Vec::new(),
        tool_calls: Vec::new(),
        usage: Default::default(),
        structured_output: None,
        finish_reason: None,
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
    assert!(matches!(
        error,
        oc_core::harness::compaction::CompactionError::EmptySummary
    ));
}

#[test]
fn token_estimator_counts_messages_and_tools() {
    let estimator = TiktokenTokenEstimator::new();
    assert!(estimator.estimate_text("你好") > 0);
    assert!(estimator.estimate_message(&message("m", MessageRole::User, "你好")) >= 5);
    assert_eq!(estimator.estimate_tools(&[]), 0);
}
