//! 评测子系统：固定场景、离线 cassette 回放、声明式断言与指标报告。
//!
//! `EvalRunner` 端口按场景创建隔离工作区与内存存储，驱动生产
//! `StateMachineAgentLoop` 执行任务；模型调用默认由 cassette 回放，保证 CI
//! 不依赖网络与真实模型费用。报告固定输出成功率、步数、token、成本与
//! 延迟 p50/p95。

mod assertions;
mod judge;
mod loader;
mod metrics;
mod ports;
mod runner;
mod scenario_support;
mod slo;
mod trials;
mod types;

pub use assertions::{AssertionInput, evaluate_assertions};
pub use judge::{NoopEvalJudge, ProviderEvalJudge, parse_verdict};
pub use loader::FileScenarioLoader;
pub use metrics::{percentile_ms, render_markdown, summarize};
pub use ports::{
    EvalFuture, EvalJudge, EvalJudgeRequest, EvalProviderFactory, EvalProviderHandle, EvalRunner,
    EvalStoreFactory, ScenarioLoader,
};
pub use runner::{CassetteEvalProviderFactory, DefaultEvalRunner, EvalRunnerOptions};
pub use slo::EvalSloThresholds;
pub use trials::{
    DEFAULT_EVAL_TRIALS, EvalJudgeVerdict, EvalTrialSummary, EvalTrials,
    MAX_EVAL_JUDGE_RUBRIC_CHARS, MAX_EVAL_TRIALS, pass_at_k,
};
pub use types::{
    EvalAssertions, EvalError, EvalReport, EvalScenario, EvalScenarioResult, EvalSettingsOverride,
    EvalSuite, EvalSummary, ExpectedFile, validate_scenario_id, validate_workspace_relative_path,
};
