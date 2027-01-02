//! 压缩评测集：从固定样例验证压缩覆盖关键事实、工具配对与无需压缩边界。

mod common;

use std::sync::Arc;

use common::temp_root;
use oc_core::SqliteDatabase;
use oc_core::domain::models::MessageDraft;
use oc_core::harness::compaction::{
    CompactionEngine, CompactionFuture, CompactionPolicy, CompactionReason, CompactionRequest,
    DefaultCompactionEngine, RecentTokenCutPointSelector, SummaryGenerator, SummaryInput,
    SummaryOutput,
};
use oc_core::harness::{CancelToken, CompactionEngineDeps, TiktokenTokenEstimator};
use oc_protocol::{MessageRole, ToolCallSpec};
use serde::Deserialize;
use serde_json::json;

#[derive(Debug, Deserialize)]
struct CompactionCase {
    id: String,
    keep_recent_tokens: u64,
    expected_keywords: Vec<String>,
    messages: Vec<MessageSpec>,
    expect_compacted: bool,
}

#[derive(Debug, Deserialize)]
struct MessageSpec {
    role: String,
    content: String,
    #[serde(default)]
    tool_calls: Vec<ToolCallSpec>,
    #[serde(default)]
    tool_call_id: Option<String>,
}

struct KeywordSummary {
    keywords: Vec<String>,
}

impl SummaryGenerator for KeywordSummary {
    fn summarize(
        &self,
        input: SummaryInput,
        _cancel: CancelToken,
    ) -> CompactionFuture<'_, Result<SummaryOutput, oc_core::harness::compaction::CompactionError>>
    {
        Box::pin(async move {
            for keyword in &self.keywords {
                assert!(
                    input.transcript.contains(keyword),
                    "压缩摘要输入必须覆盖关键事实：{keyword}"
                );
            }
            Ok(SummaryOutput {
                summary: format!("压缩摘要：{}", self.keywords.join("；")),
                usage: Default::default(),
                model: input.model,
            })
        })
    }
}

fn role(raw: &str) -> MessageRole {
    match raw {
        "user" => MessageRole::User,
        "assistant" => MessageRole::Assistant,
        "tool" => MessageRole::Tool,
        "system" => MessageRole::System,
        other => panic!("未知角色：{other}"),
    }
}

async fn run_case(case: &CompactionCase) -> bool {
    let root = temp_root(&format!("oc-compaction-eval-{}", case.id));
    let repositories = SqliteDatabase::open(root.join("core.db"))
        .await
        .expect("打开数据库")
        .repositories();
    std::fs::create_dir_all(root.join("project")).expect("创建项目目录");
    let project = repositories
        .projects
        .add_project(
            root.join("project").to_string_lossy().into_owned(),
            "eval".to_owned(),
        )
        .await
        .expect("创建项目");
    let session = repositories
        .sessions
        .create_session(oc_protocol::CreateSessionParams {
            project_id: project.id,
            title: case.id.clone(),
            mode: None,
            agent_profile: None,
            cwd: None,
            additional_dirs: Vec::new(),
            worktree: None,
        })
        .await
        .expect("创建会话");
    for message in &case.messages {
        let mut draft =
            MessageDraft::text(&session.id, role(&message.role), message.content.clone());
        draft.tool_calls = message.tool_calls.clone();
        draft.tool_call_id = message.tool_call_id.clone();
        repositories
            .messages
            .append_message(draft)
            .await
            .expect("写入消息");
    }
    let engine = DefaultCompactionEngine::new(CompactionEngineDeps {
        messages: repositories.messages.clone(),
        compactions: repositories.compactions.clone(),
        estimator: Arc::new(TiktokenTokenEstimator::new()),
        cut_selector: Arc::new(RecentTokenCutPointSelector),
        summary_generator: Arc::new(KeywordSummary {
            keywords: case.expected_keywords.clone(),
        }),
        clock: repositories_clock(),
    });
    let request = CompactionRequest {
        session_id: session.id.clone(),
        reason: CompactionReason::Manual,
        instructions: None,
        policy: CompactionPolicy {
            system_prompt: "system".to_owned(),
            model: "eval-summary".to_owned(),
            keep_recent_tokens: case.keep_recent_tokens,
            max_input_chars: 8_000,
            tools: Vec::new(),
        },
    };
    let (_tx, cancel) = tokio::sync::watch::channel(false);
    let outcome = engine.compact(request, cancel).await.expect("压缩执行");
    assert_eq!(
        outcome.is_some(),
        case.expect_compacted,
        "场景 {} 压缩预期不符",
        case.id
    );
    if let Some(outcome) = &outcome {
        assert!(outcome.tokens_before > 0, "必须记录压缩前 token");
        assert!(
            outcome.compaction.first_kept_message_id.is_some(),
            "必须记录保留切点"
        );
        assert!(
            repositories
                .compactions
                .latest_compaction(&session.id)
                .await
                .expect("读取压缩记录")
                .is_some(),
            "压缩结果必须持久化"
        );
        for keyword in &case.expected_keywords {
            assert!(
                outcome.compaction.summary.contains(keyword),
                "摘要必须保留关键事实：{keyword}"
            );
        }
    }
    outcome.is_some()
}

fn repositories_clock() -> Arc<dyn oc_core::harness::Clock> {
    Arc::new(oc_core::harness::SystemClock)
}

#[tokio::test]
async fn compaction_eval_suite_passes_all_cases() {
    let raw = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../evals/compaction/cases.json"
    ))
    .expect("读取压缩评测集");
    let cases: Vec<CompactionCase> = serde_json::from_str(&raw).expect("解析评测集");
    assert!(cases.len() >= 3, "压缩评测集至少包含三类样例");
    let mut compacted = 0usize;
    for case in &cases {
        if run_case(case).await {
            compacted += 1;
        }
    }
    let report = json!({
        "cases": cases.len(),
        "compacted": compacted,
        "skipped": cases.len() - compacted
    });
    assert_eq!(report["cases"], cases.len());
}
