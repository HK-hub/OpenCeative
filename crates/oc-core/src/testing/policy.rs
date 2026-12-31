//! 策略管道幂等与护栏单元测试。

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use oc_protocol::ApprovalRisk;
use oc_protocol::tools;
use serde_json::json;

use crate::harness::policy::{
    PolicyAction, PolicyDecision, PolicyEvaluator, PolicyInput, PolicyPipeline, PolicyScope,
};

#[derive(Default)]
struct CountingEvaluator {
    calls: AtomicUsize,
}

impl PolicyEvaluator for CountingEvaluator {
    fn evaluate(&self, _input: &PolicyInput) -> PolicyDecision {
        self.calls.fetch_add(1, Ordering::SeqCst);
        PolicyDecision::allow("计数评估器允许")
    }
}

fn command_input(command: serde_json::Value) -> PolicyInput {
    PolicyInput::new(
        tools::RUN_COMMAND,
        ApprovalRisk::High,
        command,
        "/workspace",
        PolicyScope::default(),
    )
}

#[test]
fn ensure_builtin_does_not_double_wrap_existing_pipeline() {
    let counter = Arc::new(CountingEvaluator::default());
    let first = PolicyPipeline::ensure_builtin(counter.clone());
    assert!(first.guardrails_applied());
    let second = PolicyPipeline::ensure_builtin(Arc::clone(&first));
    assert!(second.guardrails_applied());

    let decision = second.evaluate(&command_input(json!({"program": "echo", "args": ["ok"]})));
    assert_eq!(decision.action, PolicyAction::Allow);
    assert_eq!(
        counter.calls.load(Ordering::SeqCst),
        1,
        "已包裹的策略管道不得再次调用底层评估器"
    );
}

#[test]
fn ensure_builtin_still_applies_guardrails_to_raw_evaluator() {
    let counter = Arc::new(CountingEvaluator::default());
    let wrapped = PolicyPipeline::ensure_builtin(counter.clone());
    assert!(wrapped.guardrails_applied());

    let decision = wrapped.evaluate(&command_input(
        json!({"program": "rm", "args": ["-rf", "/"]}),
    ));
    assert_eq!(decision.action, PolicyAction::Deny);
    assert_eq!(
        counter.calls.load(Ordering::SeqCst),
        0,
        "危险命令护栏应在规则评估前拒绝"
    );
}
