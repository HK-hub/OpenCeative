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
    EvalFuture, EvalProviderFactory, EvalProviderHandle, EvalRunner, EvalStoreFactory,
};
use super::scenario_support::{
    build_loop, build_result, cleanup_workspace, count_tool_calls, create_session, elapsed_ms,
    load_events, prepare_workspace, store_error,
};
use super::types::{EvalError, EvalReport, EvalScenario, EvalScenarioResult, EvalSuite};

/// 评测运行器选项。
#[derive(Debug, Clone)]
pub struct EvalRunnerOptions {
    /// 基础 Harness 设置；场景在其上应用受控覆盖并执行完整校验。
    pub base_settings: HarnessSettings,
    /// 可选工作区根目录；未设置时使用系统临时目录。
    pub workspace_root: Option<PathBuf>,
    /// 是否保留场景工作区目录用于排查失败原因。
    pub keep_workspaces: bool,
}

impl Default for EvalRunnerOptions {
    fn default() -> Self {
        let mut base_settings = HarnessSettings::default();
        // 评测默认关闭技能目录扫描：宿主 `~/.opencreative/skills` 会注入
        // 系统提示词，破坏 cassette 在不同机器上的逐字段回放确定性。
        base_settings.skills.enabled = false;
        Self {
            base_settings,
            workspace_root: None,
            keep_workspaces: false,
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
        let prepared = match prepare_workspace(&self.options, scenario) {
            Ok(prepared) => prepared,
            Err(error) => return Ok(EvalScenarioResult::failed(scenario, error.to_string())),
        };
        let outcome = self
            .execute_scenario(scenario, &prepared.workspace, settings, cancel)
            .await;
        let latency_ms = elapsed_ms(started);
        if !self.options.keep_workspaces {
            cleanup_workspace(&prepared.cleanup_root);
        }
        match outcome {
            Ok(mut result) => {
                result.latency_ms = latency_ms;
                Ok(result)
            }
            Err(EvalError::Cancelled) => Err(EvalError::Cancelled),
            Err(error) => Ok(EvalScenarioResult::failed(scenario, error.to_string())),
        }
    }

    async fn execute_scenario(
        &self,
        scenario: &EvalScenario,
        workspace: &Path,
        settings: HarnessSettings,
        cancel: CancelToken,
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
        if let Some(finalize) = finalize
            && let Err(error) = finalize()
        {
            failures.push(error.to_string());
        }
        Ok(build_result(scenario, failures, &model_calls, tool_calls))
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
