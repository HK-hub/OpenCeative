//! Turn 阶段遥测测试：成功、取消与准备失败路径都必须结束阶段计时与 span。

mod common;

use std::sync::Arc;

use common::harness_support::final_response;
use common::{setup_session, temp_root};
use oc_core::harness::{
    AgentLoopDeps, AutoApprovalGateway, ChatProvider, HarnessSettings, HookRegistry,
    InMemoryTelemetry, InMemoryToolRegistry, LoopRuntime, MockProvider, RulePolicyEvaluator,
    StateMachineAgentLoop, TelemetrySink, default_code_rules,
};
use oc_protocol::ApprovalDecision;

fn build_driver(
    repositories: &oc_core::Repositories,
    provider: Arc<dyn ChatProvider>,
) -> (StateMachineAgentLoop, Arc<InMemoryTelemetry>) {
    let mut runtime = LoopRuntime::for_repositories(&provider, repositories);
    let telemetry = Arc::new(InMemoryTelemetry::new());
    runtime.telemetry = telemetry.clone() as Arc<dyn TelemetrySink>;
    let driver = StateMachineAgentLoop::with_runtime(
        AgentLoopDeps {
            repositories: repositories.clone(),
            provider,
            tools: Arc::new(InMemoryToolRegistry::builtin_code()),
            policy: Arc::new(RulePolicyEvaluator::new(default_code_rules())),
            approvals: Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
            settings: Arc::new(HarnessSettings::default()),
            hooks: Arc::new(HookRegistry::empty()),
        },
        Arc::new(runtime),
    );
    (driver, telemetry)
}

fn stage_names(telemetry: &InMemoryTelemetry) -> Vec<String> {
    telemetry
        .snapshot()
        .histograms
        .into_iter()
        .filter(|sample| sample.metric == "turn.stage.duration_ms")
        .filter_map(|sample| sample.attributes.get("stage").cloned())
        .collect()
}

#[tokio::test]
async fn successful_turn_emits_all_stage_metrics() {
    let root = temp_root("oc-stage-success");
    let (repositories, session_id) = setup_session(&root).await;
    let provider: Arc<dyn ChatProvider> = Arc::new(MockProvider::new(vec![final_response("完成")]));
    let (driver, telemetry) = build_driver(&repositories, provider);
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "你好".to_owned(), cancel_rx)
        .await
        .expect("turn 应完成");
    let stages = stage_names(&telemetry);
    for expected in ["prepare", "start", "loop", "finish"] {
        assert!(
            stages.iter().any(|stage| stage == expected),
            "缺少阶段 {expected}"
        );
    }
    let snapshot = telemetry.snapshot();
    let stage_spans: Vec<_> = snapshot
        .spans
        .iter()
        .filter(|span| span.name == "turn.stage")
        .collect();
    assert_eq!(stage_spans.len(), 4, "每个阶段应产生一个 turn.stage span");
    assert!(
        stage_spans
            .iter()
            .all(|span| span.status == oc_core::harness::SpanStatus::Ok)
    );
}

#[tokio::test]
async fn cancelled_turn_finishes_loop_stage_with_error() {
    let root = temp_root("oc-stage-cancel");
    let (repositories, session_id) = setup_session(&root).await;
    let provider: Arc<dyn ChatProvider> =
        Arc::new(MockProvider::new(vec![final_response("不会到达")]));
    let (driver, telemetry) = build_driver(&repositories, provider);
    let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    cancel_tx.send(true).expect("发送取消信号");
    let result = driver
        .run_turn(&session_id, "取消".to_owned(), cancel_rx)
        .await
        .expect("取消应返回 cancelled 结果");
    assert_eq!(result.status, oc_protocol::TurnResultStatus::Cancelled);
    let stages = stage_names(&telemetry);
    for expected in ["prepare", "start", "loop", "finish"] {
        assert!(
            stages.iter().any(|stage| stage == expected),
            "缺少阶段 {expected}"
        );
    }
    let snapshot = telemetry.snapshot();
    let loop_span = snapshot
        .spans
        .iter()
        .find(|span| {
            span.name == "turn.stage"
                && span.attributes.get("stage").map(String::as_str) == Some("loop")
        })
        .expect("缺少 loop 阶段 span");
    assert_eq!(
        loop_span.status,
        oc_core::harness::SpanStatus::Error("cancelled".to_owned())
    );
}

#[tokio::test]
async fn prepare_failure_emits_error_stage() {
    let root = temp_root("oc-stage-prepare-fail");
    let (repositories, _session_id) = setup_session(&root).await;
    let provider: Arc<dyn ChatProvider> = Arc::new(MockProvider::new(vec![]));
    let (driver, telemetry) = build_driver(&repositories, provider);
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn("missing-session", "你好".to_owned(), cancel_rx)
        .await
        .expect_err("不存在的会话必须在准备阶段失败");
    let snapshot = telemetry.snapshot();
    let prepare_span = snapshot
        .spans
        .iter()
        .find(|span| {
            span.name == "turn.stage"
                && span.attributes.get("stage").map(String::as_str) == Some("prepare")
        })
        .expect("缺少 prepare 阶段 span");
    assert!(
        matches!(prepare_span.status, oc_core::harness::SpanStatus::Error(_)),
        "准备失败必须以错误状态结束 prepare span"
    );
    assert!(
        stage_names(&telemetry)
            .iter()
            .any(|stage| stage == "prepare"),
        "准备失败也必须记录阶段耗时"
    );
}
