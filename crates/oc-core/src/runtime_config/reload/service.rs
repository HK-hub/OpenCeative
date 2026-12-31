//! 默认设置重载器：串行解析、校验、原子发布并记录状态与遥测。

use std::sync::{Arc, Mutex, PoisonError};

use crate::config_system::{ConfigResolver, EffectiveScope};
use crate::harness::clock::Clock;
use crate::harness::hooks::{ConfigChangePayload, HookContext, HookRegistry, HookScope};
use crate::harness::settings::{LiveSettings, SettingsOverrides, SettingsProvider};
use crate::harness::telemetry::TelemetrySink;
use crate::runtime_config::{RuntimeConfig, RuntimeConfigError};

use super::classify::{ReloadBaseline, classify_restart};
use super::ports::{ReloadFuture, SettingsReloader};
use super::types::{SettingsReloadReport, SettingsReloadStatus};

const RELOAD_APPLIED_METRIC: &str = "config.reload.applied";
const RELOAD_FAILED_METRIC: &str = "config.reload.failed";
const RELOAD_RESTART_REQUIRED_METRIC: &str = "config.reload.restart_required";

/// 构造默认重载器所需依赖。
pub(crate) struct ReloaderDeps {
    pub(crate) resolver: Arc<dyn ConfigResolver>,
    pub(crate) settings: Arc<LiveSettings>,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) telemetry: Arc<dyn TelemetrySink>,
    pub(crate) overrides: SettingsOverrides,
    pub(crate) baseline: Option<RuntimeConfig>,
    pub(crate) hooks: Arc<HookRegistry>,
}

struct ReloadState {
    baseline: ReloadBaseline,
    status: SettingsReloadStatus,
}

/// 默认设置重载器；并发 `reload` 由异步互斥锁串行化，状态锁只做内存读写。
pub struct RuntimeSettingsReloader {
    resolver: Arc<dyn ConfigResolver>,
    settings: Arc<LiveSettings>,
    clock: Arc<dyn Clock>,
    telemetry: Arc<dyn TelemetrySink>,
    overrides: SettingsOverrides,
    hooks: Arc<HookRegistry>,
    reload_lock: tokio::sync::Mutex<()>,
    state: Mutex<ReloadState>,
}

impl RuntimeSettingsReloader {
    pub(crate) fn new(deps: ReloaderDeps) -> Self {
        let snapshot = deps.settings.snapshot();
        let baseline = deps
            .baseline
            .as_ref()
            .map(ReloadBaseline::from_runtime)
            .unwrap_or_else(|| ReloadBaseline::from_settings(&snapshot));
        let status = SettingsReloadStatus {
            generation: deps.settings.generation(),
            last_applied_at_ms: None,
            last_error: None,
            restart_required: Default::default(),
        };
        Self {
            resolver: deps.resolver,
            settings: deps.settings,
            clock: deps.clock,
            telemetry: deps.telemetry,
            overrides: deps.overrides,
            hooks: deps.hooks,
            reload_lock: tokio::sync::Mutex::new(()),
            state: Mutex::new(ReloadState { baseline, status }),
        }
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, ReloadState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn resolve_and_publish(&self) -> Result<SettingsReloadReport, RuntimeConfigError> {
        let resolved =
            RuntimeConfig::resolve(self.resolver.as_ref(), &EffectiveScope::default()).await?;
        let mut settings = resolved.settings.clone();
        self.overrides.apply(&mut settings);
        settings.validate()?;
        let (restart_required, baseline) = {
            let state = self.lock_state();
            classify_restart(&state.baseline, &resolved, &settings)
        };
        let generation = self.settings.replace(settings)?;
        let applied_at_ms = self.clock.now_ms();
        self.lock_state().baseline = baseline;
        self.emit_config_change(generation, restart_required.any())
            .await;
        self.finish_success(generation, applied_at_ms, restart_required);
        Ok(SettingsReloadReport {
            generation,
            applied_at_ms,
            restart_required,
        })
    }

    async fn emit_config_change(&self, generation: u64, restart_required: bool) {
        let payload = ConfigChangePayload {
            source: "reload".to_owned(),
            generation,
            restart_required,
        };
        let scope = HookScope::new("", "", "", ".");
        let _ = self
            .hooks
            .evaluate_async(&HookContext::config_change(scope, payload))
            .await;
    }

    fn finish_success(
        &self,
        generation: u64,
        applied_at_ms: u64,
        restart_required: super::types::RestartRequirements,
    ) {
        let mut state = self.lock_state();
        state.status = SettingsReloadStatus {
            generation,
            last_applied_at_ms: Some(applied_at_ms),
            last_error: None,
            restart_required,
        };
        drop(state);
        self.telemetry.counter(RELOAD_APPLIED_METRIC, 1, &[]);
        if restart_required.any() {
            self.telemetry
                .counter(RELOAD_RESTART_REQUIRED_METRIC, 1, &[]);
            tracing::warn!(
                generation,
                provider = restart_required.provider,
                mcp = restart_required.mcp,
                outbox = restart_required.outbox,
                tool_registration = restart_required.tool_registration,
                subagent_concurrency = restart_required.subagent_concurrency,
                "配置已发布，但部分启动期配置需重启 Core 才能生效"
            );
        }
    }

    fn record_failure(&self, error: &RuntimeConfigError) {
        let message = error.to_string();
        self.lock_state().status.last_error = Some(message.clone());
        self.telemetry.counter(RELOAD_FAILED_METRIC, 1, &[]);
        tracing::warn!(error = %message, "配置热加载失败，保留上一代设置");
    }
}

impl SettingsReloader for RuntimeSettingsReloader {
    fn reload(&self) -> ReloadFuture<'_, Result<SettingsReloadReport, RuntimeConfigError>> {
        Box::pin(async move {
            let _guard = self.reload_lock.lock().await;
            let result = self.resolve_and_publish().await;
            if let Err(error) = &result {
                self.record_failure(error);
            }
            result
        })
    }

    fn status(&self) -> SettingsReloadStatus {
        self.lock_state().status.clone()
    }
}
