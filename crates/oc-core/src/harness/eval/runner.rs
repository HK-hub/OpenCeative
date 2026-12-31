//! 评测运行器默认实现：工作区隔离、生产 AgentLoop 驱动与单场景错误隔离。
//!
//! 每个场景使用独立临时工作区、独立内存 SQLite 仓储与独立 Provider 句柄；
//! 单场景失败记录为失败结果并继续后续场景，取消信号优先终止全部评测。
//! 默认关闭用户 Skill 目录扫描，避免宿主环境影响 cassette 回放确定性。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use crate::harness::execution::CancelToken;
use crate::harness::provider::ChatProvider;
use crate::harness::provider::{
    CassetteId, CassetteProvider, CassetteStore, PathSubstitutionCanonicalizer,
};
use crate::harness::settings::HarnessSettings;

use super::assertions::{AssertionInput, evaluate_assertions};
use super::metrics::summarize;
use super::ports::{
    EvalFuture, EvalJudge, EvalJudgeRequest, EvalProviderFactory, EvalProviderHandle, EvalRunner,
    EvalStoreFactory,
};
use super::scenario_support::{
    build_loop, build_result, cleanup_workspace, count_tool_calls, create_session, elapsed_ms,
    load_events, prepare_workspace, store_error,
};
use super::trials::{EvalTrialSummary, pass_at_k};
use super::types::{EvalError, EvalReport, EvalScenario, EvalScenarioResult, EvalSuite};

/// 评测运行器选项。
#[derive(Clone)]
pub struct EvalRunnerOptions {
    /// 基础 Harness 设置；场景在其上应用受控覆盖并执行完整校验。
    pub base_settings: HarnessSettings,
    /// 可选工作区根目录；未设置时使用系统临时目录。
    pub workspace_root: Option<PathBuf>,
    /// 是否保留场景工作区目录用于排查失败原因。
    pub keep_workspaces: bool,
    /// 可选 judge；场景配置 `judge_rubric` 时必须注入。
    pub judge: Option<Arc<dyn EvalJudge>>,
}

impl Default for EvalRunnerOptions {
    fn default() -> Self {
        let mut base_settings = HarnessSettings::default();
        // 评测默认关闭技能目录扫描：宿主 `~/.opencreative/skills` 会注入
        // 系统提示词，破坏 cassette 在不同机器上的逐字段回放确定性。
        base_settings.skills.enabled = false;
        // 评测按 cassette 顺序确定性回放，后台并发摘要会破坏请求顺序。
        base_settings.background_compaction = false;
        Self {
            base_settings,
            workspace_root: None,
            keep_workspaces: false,
            judge: None,
        }
    }
}

/// 默认评测运行器：顺序执行场景并通过 [`summarize`] 汇总报告。
pub struct DefaultEvalRunner {
    provider_factory: Arc<dyn EvalProviderFactory>,
    store_factory: Arc<dyn EvalStoreFactory>,
    options: EvalRunnerOptions,
}

impl DefaultEvalRunner {
    /// 使用 Provider 工厂、存储工厂与运行选项构造运行器。
    pub fn new(
        provider_factory: Arc<dyn EvalProviderFactory>,
        store_factory: Arc<dyn EvalStoreFactory>,
        options: EvalRunnerOptions,
    ) -> Self {
        Self {
            provider_factory,
            store_factory,
            options,
        }
    }

    /// 注入 LLM-as-judge 实现。
    pub fn with_judge(mut self, judge: Arc<dyn EvalJudge>) -> Self {
        self.options.judge = Some(judge);
        self
    }

    async fn run_scenario(
        &self,
        scenario: &EvalScenario,
        cancel: CancelToken,
    ) -> Result<EvalScenarioResult, EvalError> {
        let started = Instant::now();
        let mut settings = self.options.base_settings.clone();
        if let Err(error) = scenario
            .validate()
            .and_then(|()| scenario.apply_settings(&mut settings))
        {
            return Ok(EvalScenarioResult::failed(scenario, error.to_string()));
        }
        let mut results = Vec::with_capacity(usize::try_from(scenario.trials.trials).unwrap_or(1));
        for trial in 1..=scenario.trials.trials {
            if *cancel.borrow() {
                return Err(EvalError::Cancelled);
            }
            let prepared = match prepare_workspace(&self.options, scenario) {
                Ok(prepared) => prepared,
                Err(error) => {
                    results.push(EvalScenarioResult::failed(scenario, error.to_string()));
                    continue;
                }
            };
            let outcome = self
                .execute_scenario(
                    scenario,
                    &prepared.workspace,
                    settings.clone(),
                    cancel.clone(),
                    trial,
                )
                .await;
            if !self.options.keep_workspaces {
                cleanup_workspace(&prepared.cleanup_root);
            }
            match outcome {
                Ok(result) => results.push(result),
                Err(EvalError::Cancelled) => return Err(EvalError::Cancelled),
                Err(error) => results.push(EvalScenarioResult::failed(scenario, error.to_string())),
            }
        }
        Ok(aggregate_trials(scenario, results, elapsed_ms(started)))
    }

    async fn execute_scenario(
        &self,
        scenario: &EvalScenario,
        workspace: &Path,
        settings: HarnessSettings,
        cancel: CancelToken,
        trial: u32,
    ) -> Result<EvalScenarioResult, EvalError> {
        let EvalProviderHandle { provider, finalize } =
            self.provider_factory.create(scenario, workspace).await?;
        let repositories = self.store_factory.create().await?;
        let session_id = create_session(&repositories, scenario, workspace).await?;
        let driver = build_loop(&repositories, provider, settings);
        let outcome = driver
            .run_turn(&session_id, scenario.prompt.clone(), cancel.clone())
            .await;
        if *cancel.borrow() {
            return Err(EvalError::Cancelled);
        }
        let model_calls = repositories
            .model_calls
            .list_by_session(&session_id)
            .await
            .map_err(store_error)?;
        let events = load_events(&repositories, &session_id).await?;
        let tool_calls = count_tool_calls(&events);
        let mut failures = evaluate_assertions(&AssertionInput {
            scenario,
            workspace,
            outcome: outcome.as_ref(),
            events: &events,
            model_calls: &model_calls,
            tool_calls,
        });
        let mut judge_verdict = None;
        if let Some(rubric) = scenario.trials.judge_rubric.as_deref() {
            match self.options.judge.as_deref() {
                Some(judge) => {
                    let final_response = outcome
                        .as_ref()
                        .map(|result| result.final_response.as_str())
                        .unwrap_or_default();
                    match judge
                        .judge(
                            EvalJudgeRequest {
                                scenario,
                                final_response,
                                rubric,
                                trial,
                            },
                            cancel.clone(),
                        )
                        .await
                    {
                        Ok(verdict) => {
                            if !verdict.passed {
                                failures.push(format!(
                                    "judge 判定失败：{}",
                                    verdict.reason.as_deref().unwrap_or("未给出理由")
                                ));
                            }
                            judge_verdict = Some(verdict);
                        }
                        Err(error) => failures.push(format!("judge 调用失败：{error}")),
                    }
                }
                None => failures.push("场景配置了 judge_rubric 但未注入 EvalJudge".to_owned()),
            }
        }
        if let Some(finalize) = finalize
            && let Err(error) = finalize()
        {
            failures.push(error.to_string());
        }
        let mut result = build_result(scenario, failures, &model_calls, tool_calls);
        result.trial_summary.judge = judge_verdict;
        Ok(result)
    }
}

impl EvalRunner for DefaultEvalRunner {
    fn run(
        &self,
        suite: EvalSuite,
        cancel: CancelToken,
    ) -> EvalFuture<'_, Result<EvalReport, EvalError>> {
        Box::pin(async move {
            let mut results = Vec::with_capacity(suite.scenarios.len());
            for scenario in &suite.scenarios {
                if *cancel.borrow() {
                    return Err(EvalError::Cancelled);
                }
                results.push(self.run_scenario(scenario, cancel.clone()).await?);
            }
            Ok(summarize(&suite.name, results))
        })
    }
}

/// 把多次试验聚合为场景结果：任一次通过即场景通过，指标按次累加。
fn aggregate_trials(
    scenario: &EvalScenario,
    results: Vec<EvalScenarioResult>,
    latency_ms: u64,
) -> EvalScenarioResult {
    let trials = u32::try_from(results.len()).unwrap_or(u32::MAX);
    let passed_trials =
        u32::try_from(results.iter().filter(|result| result.passed).count()).unwrap_or(u32::MAX);
    let mut failures = Vec::new();
    for (index, result) in results.iter().enumerate() {
        if result.passed {
            continue;
        }
        for failure in &result.failures {
            failures.push(format!("trial {}/{}：{failure}", index + 1, trials));
        }
    }
    let sum = |field: fn(&EvalScenarioResult) -> u64| -> u64 {
        results.iter().map(field).fold(0_u64, u64::saturating_add)
    };
    EvalScenarioResult {
        scenario_id: scenario.id.clone(),
        name: scenario.name.clone(),
        passed: passed_trials > 0,
        failures,
        model_calls: u32::try_from(
            results
                .iter()
                .map(|result| u64::from(result.model_calls))
                .fold(0_u64, u64::saturating_add),
        )
        .unwrap_or(u32::MAX),
        tool_calls: u32::try_from(
            results
                .iter()
                .map(|result| u64::from(result.tool_calls))
                .fold(0_u64, u64::saturating_add),
        )
        .unwrap_or(u32::MAX),
        input_tokens: sum(|result| result.input_tokens),
        output_tokens: sum(|result| result.output_tokens),
        cache_read_tokens: sum(|result| result.cache_read_tokens),
        cache_write_tokens: sum(|result| result.cache_write_tokens),
        cost_micros: sum(|result| result.cost_micros),
        latency_ms,
        trial_summary: EvalTrialSummary {
            trials,
            passed: passed_trials,
            pass_at_k: scenario
                .trials
                .pass_at_k
                .map(|k| pass_at_k(trials, passed_trials, k)),
            judge: results
                .iter()
                .rev()
                .find_map(|result| result.trial_summary.judge.clone()),
        },
    }
}

/// Cassette 回放 Provider 工厂：按场景标识加载 cassette 并校验全部消费。
pub struct CassetteEvalProviderFactory {
    store: Arc<dyn CassetteStore>,
}

impl CassetteEvalProviderFactory {
    /// 使用 cassette 存储构造工厂。
    pub fn new(store: Arc<dyn CassetteStore>) -> Self {
        Self { store }
    }
}

impl EvalProviderFactory for CassetteEvalProviderFactory {
    fn create(
        &self,
        scenario: &EvalScenario,
        workspace: &Path,
    ) -> EvalFuture<'_, Result<EvalProviderHandle, EvalError>> {
        let store = Arc::clone(&self.store);
        let cassette = scenario.cassette.clone();
        let workspace = workspace.to_path_buf();
        Box::pin(async move {
            let id = CassetteId::new(cassette).map_err(cassette_error)?;
            let canonicalizer = Arc::new(PathSubstitutionCanonicalizer::for_workspace(&workspace));
            let cassette = Arc::new(
                CassetteProvider::replay_with(store, id, canonicalizer)
                    .await
                    .map_err(cassette_error)?,
            );
            let verifier = Arc::clone(&cassette);
            let provider: Arc<dyn ChatProvider> = cassette;
            let finalize = Some(
                Box::new(move || verifier.verify_consumed().map_err(cassette_error))
                    as Box<dyn FnOnce() -> Result<(), EvalError> + Send>,
            );
            Ok(EvalProviderHandle { provider, finalize })
        })
    }
}

fn cassette_error(error: impl std::fmt::Display) -> EvalError {
    EvalError::Cassette(error.to_string())
}
