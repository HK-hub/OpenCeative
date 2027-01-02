//! Harness 热路径微基准（criterion）：状态机、策略、Token 估算、预算规划与压缩切点。
//!
//! 仅测纯算法与无 IO 路径；共享 CI 只编译不运行计时。基线对比：
//! `cargo bench -p oc-core --bench harness_hot_paths -- --save-baseline main`
//! `cargo bench -p oc-core --bench harness_hot_paths -- --baseline main`

use std::hint::black_box;
use std::path::PathBuf;

use criterion::{Criterion, criterion_group, criterion_main};

use oc_agent::{AgentRun, AgentRunConfig};
use oc_core::harness::provider::{
    CassetteRequestCanonicalizer, ChatMessage, ChatRequest, PathSubstitutionCanonicalizer,
    TiktokenEncoding,
};
use oc_core::harness::terminal_session::OutputRing;
use oc_core::harness::{
    ContextBudgetInput, ContextBudgetPlanner, CutPointSelector, DefaultContextBudgetPlanner,
    PolicyEvaluator, PolicyInput, PolicyScope, RecentTokenCutPointSelector, RulePolicyEvaluator,
    TiktokenTokenEstimator, TokenEstimator, default_capabilities, default_code_rules,
};
use oc_protocol::{ApprovalRisk, MessageNode, MessageRole};

const BENCH_RUN_MAX_MODEL_CALLS: u32 = 8;
const BENCH_TEXT_REPEAT: usize = 64;
const BENCH_MESSAGE_COUNT: usize = 128;
const BENCH_MESSAGE_CONTENT_CHARS: usize = 64;
const BENCH_KEEP_RECENT_TOKENS: u64 = 2_000;
const BENCH_CONTEXT_WINDOW_TOKENS: u64 = 128_000;
const BENCH_RESERVE_TOKENS: u64 = 16_000;
const BENCH_ESTIMATED_TOKENS: u64 = 32_000;
const BENCH_MODEL: &str = "gpt-4o-mini";

fn bench_agent_run(criterion: &mut Criterion) {
    let config = AgentRunConfig::new(
        "run-bench",
        "session-bench",
        "turn-bench",
        BENCH_RUN_MAX_MODEL_CALLS,
    );
    criterion.bench_function("agent_run/single_final_turn", |bencher| {
        bencher.iter(|| {
            let mut run = AgentRun::new(config.clone());
            let _ = black_box(run.next_step());
            let _ = black_box(run.record_model_response(Vec::new(), Some("done".to_owned())));
            let _ = black_box(run.next_step());
        });
    });
}

fn bench_policy(criterion: &mut Criterion) {
    let evaluator = RulePolicyEvaluator::new(default_code_rules());
    let cwd = PathBuf::from(".");
    let mut group = criterion.benchmark_group("policy/evaluate");
    for tool_name in ["read_file", "write_file"] {
        let input = PolicyInput::new(
            tool_name,
            ApprovalRisk::Medium,
            serde_json::json!({"path": "src/main.rs"}),
            &cwd,
            PolicyScope::default(),
        );
        group.bench_function(tool_name, |bencher| {
            bencher.iter(|| black_box(evaluator.evaluate(black_box(&input))));
        });
    }
    group.finish();
}

fn bench_token_estimation(criterion: &mut Criterion) {
    let text = "OpenCreative local harness benchmark text ".repeat(BENCH_TEXT_REPEAT);
    criterion.bench_function("token_estimator/estimate_text_uncached", |bencher| {
        bencher.iter(|| {
            let estimator = TiktokenTokenEstimator::new();
            black_box(estimator.estimate_text(black_box(&text)))
        });
    });
    let cached = TiktokenTokenEstimator::new();
    let _ = cached.estimate_text(&text);
    criterion.bench_function("token_estimator/estimate_text_cached", |bencher| {
        bencher.iter(|| black_box(cached.estimate_text(black_box(&text))));
    });
}

fn bench_context_budget(criterion: &mut Criterion) {
    let capabilities = default_capabilities(BENCH_MODEL);
    let planner = DefaultContextBudgetPlanner;
    criterion.bench_function("context_budget/plan", |bencher| {
        bencher.iter(|| {
            let input = ContextBudgetInput {
                capabilities: &capabilities,
                configured_context_window_tokens: BENCH_CONTEXT_WINDOW_TOKENS,
                configured_reserve_tokens: BENCH_RESERVE_TOKENS,
                estimated_tokens: BENCH_ESTIMATED_TOKENS,
            };
            black_box(planner.plan(input))
        });
    });
}

fn bench_compaction_cut_point(criterion: &mut Criterion) {
    let estimator = TiktokenTokenEstimator::new();
    let content = "x".repeat(BENCH_MESSAGE_CONTENT_CHARS);
    let messages: Vec<MessageNode> = (0..BENCH_MESSAGE_COUNT)
        .map(|index| MessageNode {
            attachments: Vec::new(),
            id: format!("m-{index}"),
            session_id: "session-bench".to_owned(),
            parent_id: None,
            role: if index % 2 == 0 {
                MessageRole::User
            } else {
                MessageRole::Assistant
            },
            content: content.clone(),
            reasoning: Vec::new(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            created_at_ms: 0,
        })
        .collect();
    let selector = RecentTokenCutPointSelector;
    criterion.bench_function("compaction/cut_point_128_messages", |bencher| {
        bencher.iter(|| {
            black_box(selector.select(black_box(&messages), BENCH_KEEP_RECENT_TOKENS, &estimator))
        });
    });
}

fn bench_terminal_output_ring(criterion: &mut Criterion) {
    let chunk = vec![b'x'; 4 * 1024];
    criterion.bench_function("terminal/ring_push_4kib", |bencher| {
        let mut ring = OutputRing::new(8 * 1024 * 1024);
        bencher.iter(|| {
            ring.push(black_box(&chunk));
        });
    });
    let mut ring = OutputRing::new(8 * 1024 * 1024);
    for _ in 0..1024 {
        ring.push(&chunk);
    }
    let total = ring.total_written();
    let cursor = total.saturating_sub(64 * 1024);
    criterion.bench_function("terminal/ring_read_cursor", |bencher| {
        bencher.iter(|| black_box(ring.read_after(cursor, 64 * 1024)));
    });
}

fn bench_cassette_canonicalization(criterion: &mut Criterion) {
    let workspace = "/home/example/opencreative-workspace";
    let canonicalizer = PathSubstitutionCanonicalizer::new(workspace);
    let mut content = format!("文件位于 {workspace}/src/main.rs，平台：linux，shell：/bin/bash\n");
    content.push_str(&"hello cassette replay\n".repeat(BENCH_TEXT_REPEAT));
    let request = ChatRequest {
        model: BENCH_MODEL.to_owned(),
        messages: vec![ChatMessage::user(content)],
        tools: Vec::new(),
        structured_output: None,
        prompt_cache: None,
        max_output_tokens: None,
        reasoning_effort: None,
    };
    criterion.bench_function("cassette/canonicalize_request", |bencher| {
        bencher.iter(|| black_box(canonicalizer.canonicalize(black_box(request.clone()))));
    });
}

fn bench_model_aware_encoding(criterion: &mut Criterion) {
    let models = [
        "gpt-5",
        "claude-sonnet",
        "gpt-4",
        "text-davinci-003",
        "davinci",
    ];
    criterion.bench_function("tokenizer/model_encoding_for_model", |bencher| {
        bencher.iter(|| {
            for model in models {
                black_box(TiktokenEncoding::for_model(black_box(model)));
            }
        });
    });
}

criterion_group!(
    benches,
    bench_agent_run,
    bench_policy,
    bench_token_estimation,
    bench_context_budget,
    bench_compaction_cut_point,
    bench_terminal_output_ring,
    bench_cassette_canonicalization,
    bench_model_aware_encoding
);
criterion_main!(benches);
