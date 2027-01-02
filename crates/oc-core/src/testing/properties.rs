//! 性质测试（proptest）：SSE 分块不变性、路径逃逸、token 估算与压缩切点不变量。

use bytes::Bytes;
use futures_util::StreamExt;
use oc_protocol::{MessageNode, MessageRole};
use proptest::prelude::*;
use tokio::sync::watch;

use crate::harness::compaction::{CutPointSelector, RecentTokenCutPointSelector};
use crate::harness::context::{TiktokenTokenEstimator, TokenEstimator};
use crate::harness::provider::sse::{SseEvent, SseParser, sse_provider_stream};
use crate::harness::provider::{ByteStream, ProviderError, ProviderEvent};
use crate::harness::tools::ToolError;
use crate::harness::tools::support::resolve_workspace_path;

const SSE_PROPERTY_CASES: u32 = 64;
const MESSAGE_OVERHEAD_TOKENS: u64 = 4;
const MAX_SSE_PAYLOAD_CHARS: usize = 24;
const MAX_TOOL_CONTENT_CHARS: usize = 32;

struct EchoParser;

impl SseParser for EchoParser {
    fn on_event(&mut self, event: SseEvent) -> Result<Vec<ProviderEvent>, ProviderError> {
        Ok(vec![ProviderEvent::TextDelta { delta: event.data }])
    }

    fn finish(&mut self) -> Result<Vec<ProviderEvent>, ProviderError> {
        Ok(Vec::new())
    }
}

struct CharEstimator;

impl TokenEstimator for CharEstimator {
    fn estimate_text(&self, text: &str) -> u64 {
        u64::try_from(text.chars().count()).unwrap_or(u64::MAX)
    }

    fn estimate_message(&self, message: &MessageNode) -> u64 {
        self.estimate_text(&message.content).saturating_add(1)
    }

    fn estimate_tools(&self, _tools: &[crate::harness::provider::ToolDefinition]) -> u64 {
        0
    }
}

fn run_async<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("构建测试运行时")
        .block_on(future)
}

async fn decode_sse(chunks: Vec<Vec<u8>>) -> Result<Vec<ProviderEvent>, ProviderError> {
    let body: ByteStream = Box::pin(futures_util::stream::iter(
        chunks.into_iter().map(|chunk| Ok(Bytes::from(chunk))),
    ));
    let (_tx, cancel) = watch::channel(false);
    let mut stream = sse_provider_stream(body, EchoParser, cancel, Vec::new());
    let mut events = Vec::new();
    while let Some(item) = stream.next().await {
        events.push(item?);
    }
    Ok(events)
}

fn split_chunks(body: &str, sizes: &[u8]) -> Vec<Vec<u8>> {
    let bytes = body.as_bytes();
    let mut chunks = Vec::new();
    let mut offset = 0usize;
    for &size in sizes {
        if offset >= bytes.len() {
            break;
        }
        let end = offset.saturating_add(usize::from(size)).min(bytes.len());
        chunks.push(bytes[offset..end].to_vec());
        offset = end;
    }
    if offset < bytes.len() {
        chunks.push(bytes[offset..].to_vec());
    }
    chunks
}

fn message(index: usize, role: MessageRole, content: String) -> MessageNode {
    MessageNode {
        id: format!("message-{index}"),
        session_id: "session-prop".to_owned(),
        parent_id: None,
        role,
        content,
        attachments: Vec::new(),
        reasoning: Vec::new(),
        tool_calls: Vec::new(),
        tool_call_id: None,
        created_at_ms: 0,
    }
}

#[test]
fn sse_decode_empty_body_yields_no_events() {
    let events = run_async(decode_sse(vec![Vec::new()])).expect("空流应成功结束");
    assert!(events.is_empty());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(SSE_PROPERTY_CASES))]

    #[test]
    fn sse_decode_is_invariant_to_chunk_boundaries(
        payloads in prop::collection::vec(
            "[a-zA-Z0-9 ]{1,24}",
            0..6,
        ),
        sizes in prop::collection::vec(1u8..=7, 0..24),
    ) {
        let mut body = String::new();
        let mut expected = Vec::new();
        for payload in &payloads {
            prop_assert!(payload.len() <= MAX_SSE_PAYLOAD_CHARS);
            body.push_str("data: ");
            body.push_str(payload);
            body.push_str("\n\n");
            expected.push(payload.clone());
        }
        let whole_events =
            run_async(decode_sse(vec![body.as_bytes().to_vec()])).expect("单块解码成功");
        let chunked_events =
            run_async(decode_sse(split_chunks(&body, &sizes))).expect("分块解码成功");
        prop_assert_eq!(&whole_events, &chunked_events);
        let deltas: Vec<String> = whole_events
            .into_iter()
            .map(|event| match event {
                ProviderEvent::TextDelta { delta } => delta,
                other => panic!("非预期事件：{other:?}"),
            })
            .collect();
        prop_assert_eq!(deltas, expected);
    }

    #[test]
    fn token_estimator_respects_empty_and_message_overhead(text in "[a-zA-Z0-9 ]{1,128}") {
        let estimator = TiktokenTokenEstimator::new();
        prop_assert_eq!(estimator.estimate_text(""), 0);
        prop_assert!(estimator.estimate_text(&text) >= 1);
        let message = message(0, MessageRole::User, text);
        prop_assert!(estimator.estimate_message(&message) >= MESSAGE_OVERHEAD_TOKENS);
    }

    #[test]
    fn cut_point_never_splits_tool_pairs(
        roles in prop::collection::vec(0u8..3, 1..10),
        keep in 0u64..80,
    ) {
        let messages: Vec<MessageNode> = roles
            .iter()
            .enumerate()
            .map(|(index, code)| {
                let role = match code {
                    0 => MessageRole::User,
                    1 => MessageRole::Assistant,
                    _ => MessageRole::Tool,
                };
                let repeat = (index % 5 + 1) * 4;
                let content = "x".repeat(repeat.min(MAX_TOOL_CONTENT_CHARS));
                message(index, role, content)
            })
            .collect();
        let selector = RecentTokenCutPointSelector;
        let cut = selector.select(&messages, keep, &CharEstimator);
        prop_assert!(cut < messages.len(), "非空输入的切点必须落在消息范围内");
        if cut > 0 {
            prop_assert_ne!(messages[cut].role, MessageRole::Tool, "切点不得落在工具结果上");
        }
        let total: u64 = messages
            .iter()
            .map(|message| CharEstimator.estimate_message(message))
            .sum();
        if total <= keep {
            prop_assert_eq!(cut, 0, "预算覆盖全部消息时应全部保留");
        }
    }

    #[test]
    fn workspace_path_rejects_parent_dir_components(
        segments in prop::collection::vec("[a-zA-Z0-9_]{1,8}", 1..4),
    ) {
        let cwd = std::env::temp_dir();
        let canonical_cwd = std::fs::canonicalize(&cwd).expect("规范化临时目录");
        let safe = segments.join("/");
        let resolved = resolve_workspace_path(&cwd, &[], &safe).expect("安全相对路径应解析成功");
        prop_assert!(resolved.starts_with(&canonical_cwd));

        let escaping = format!("../{safe}");
        prop_assert!(matches!(
            resolve_workspace_path(&cwd, &[], &escaping),
            Err(ToolError::PathOutsideWorkspace(_))
        ));
        let nested_escape = format!("{safe}/../outside");
        prop_assert!(matches!(
            resolve_workspace_path(&cwd, &[], &nested_escape),
            Err(ToolError::PathOutsideWorkspace(_))
        ));
    }
}
