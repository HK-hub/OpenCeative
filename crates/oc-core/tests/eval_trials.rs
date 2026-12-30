//! 评测重复试验、pass@k 与 LLM-as-judge 端口测试。

mod common;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use oc_core::InMemoryEvalStoreFactory;
use oc_core::harness::{
    CancelToken, ChatProvider, ChatResponse, DefaultEvalRunner, EvalAssertions, EvalError,
    EvalFuture, EvalJudge, EvalJudgeRequest, EvalJudgeVerdict, EvalProviderFactory,
    EvalProviderHandle, EvalRunner, EvalRunnerOptions, EvalScenario, EvalSettingsOverride,
    EvalSuite, EvalTrials, MockProvider, NoopEvalJudge, ProviderEvalJudge, parse_verdict,
    pass_at_k,
};

struct PassingFactory;

impl EvalProviderFactory for PassingFactory {
    fn create(
        &self,
        _scenario: &EvalScenario,
        _workspace: &Path,
    ) -> EvalFuture<'_, Result<EvalProviderHandle, EvalError>> {
        Box::pin(async {
            let provider: Arc<dyn ChatProvider> = Arc::new(MockProvider::new(vec![ChatResponse {
                content: Some("ok".to_owned()),
                ..ChatResponse::default()
            }]));
            Ok(EvalProviderHandle {
                provider,
                finalize: None,
            })
        })
    }
}

struct TrialJudge;

impl EvalJudge for TrialJudge {
    fn judge<'a>(
        &'a self,
        request: EvalJudgeRequest<'a>,
        _cancel: CancelToken,
    ) -> EvalFuture<'a, Result<EvalJudgeVerdict, EvalError>> {
        Box::pin(async move {
            let passed = request.trial != 1;
            Ok(EvalJudgeVerdict {
                passed,
                reason: (!passed).then(|| "首轮不满足标准".to_owned()),
            })
        })
    }
}

fn scenario(trials: u32, pass_at_k: Option<u32>, judge_rubric: Option<&str>) -> EvalScenario {
    EvalScenario {
        id: "trials".to_owned(),
        name: "重复试验".to_owned(),
        description: String::new(),
        prompt: "请回答 ok".to_owned(),
        model: None,
        settings: EvalSettingsOverride::default(),
        cassette: "trials".to_owned(),
        workspace_files: BTreeMap::new(),
        assertions: EvalAssertions {
            final_response_contains: vec!["ok".to_owned()],
            ..EvalAssertions::default()
        },
        trials: EvalTrials {
            trials,
            pass_at_k,
            judge_rubric: judge_rubric.map(str::to_owned),
        },
    }
}

fn runner(judge: Option<Arc<dyn EvalJudge>>) -> DefaultEvalRunner {
    let options = EvalRunnerOptions {
        judge,
        ..EvalRunnerOptions::default()
    };
    DefaultEvalRunner::new(
        Arc::new(PassingFactory),
        Arc::new(InMemoryEvalStoreFactory),
        options,
    )
}

fn cancel_token() -> CancelToken {
    tokio::sync::watch::channel(false).1
}

#[tokio::test]
async fn trials_aggregate_pass_at_k_and_metrics() {
    let suite = EvalSuite {
        name: "trials-suite".to_owned(),
        scenarios: vec![scenario(3, Some(2), None)],
    };
    let report = runner(None)
        .run(suite, cancel_token())
        .await
        .expect("评测应完成");
    let result = &report.results[0];
    assert!(result.passed);
    assert_eq!(result.trial_summary.trials, 3);
    assert_eq!(result.trial_summary.passed, 3);
    assert_eq!(result.trial_summary.pass_at_k, Some(1.0));
    assert_eq!(result.model_calls, 3);
}

#[tokio::test]
async fn judge_failure_marks_trial_and_uses_unbiased_pass_at_k() {
    let suite = EvalSuite {
        name: "judge-suite".to_owned(),
        scenarios: vec![scenario(2, Some(1), Some("回答必须准确"))],
    };
    let report = runner(Some(Arc::new(TrialJudge)))
        .run(suite, cancel_token())
        .await
        .expect("评测应完成");
    let result = &report.results[0];
    assert!(result.passed, "至少一次试验通过时场景通过");
    assert_eq!(result.trial_summary.passed, 1);
    assert_eq!(result.trial_summary.pass_at_k, Some(0.5));
    assert!(
        result
            .failures
            .iter()
            .any(|failure| failure.contains("judge"))
    );
}

#[tokio::test]
async fn rubric_without_judge_fails_closed() {
    let suite = EvalSuite {
        name: "no-judge".to_owned(),
        scenarios: vec![scenario(1, None, Some("必须通过"))],
    };
    let report = runner(None)
        .run(suite, cancel_token())
        .await
        .expect("评测应完成");
    assert!(!report.results[0].passed);
    assert!(
        report.results[0]
            .failures
            .iter()
            .any(|failure| failure.contains("未注入 EvalJudge"))
    );
}

#[tokio::test]
async fn provider_judge_parses_json_and_rejects_invalid_output() {
    let provider: Arc<dyn ChatProvider> = Arc::new(MockProvider::new(vec![ChatResponse {
        content: Some("```json\n{\"passed\":false,\"reason\":\"缺少测试\"}\n```".to_owned()),
        ..ChatResponse::default()
    }]));
    let judge = ProviderEvalJudge::new(provider, "judge-model");
    let scenario = scenario(1, None, Some("必须包含测试"));
    let verdict = judge
        .judge(
            EvalJudgeRequest {
                scenario: &scenario,
                final_response: "完成",
                rubric: "必须包含测试",
                trial: 1,
            },
            cancel_token(),
        )
        .await
        .expect("judge 应返回结论");
    assert!(!verdict.passed);
    assert_eq!(verdict.reason.as_deref(), Some("缺少测试"));
    assert!(parse_verdict("not json").is_err());
    assert!(
        NoopEvalJudge
            .judge(
                EvalJudgeRequest {
                    scenario: &scenario,
                    final_response: "x",
                    rubric: "x",
                    trial: 1,
                },
                cancel_token(),
            )
            .await
            .expect("noop")
            .passed
    );
    assert_eq!(pass_at_k(4, 2, 2), 5.0 / 6.0);
}
