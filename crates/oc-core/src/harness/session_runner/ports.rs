//! 会话 runner 端口：统一许可、唤醒、恢复与外围端口访问。

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use crate::domain::repositories::WakeSource;
use crate::harness::clock::Clock;
use crate::harness::error::HarnessError;
use crate::harness::hooks::HookRegistry;
use crate::harness::provider::ChatProvider;
use crate::harness::settings::SettingsProvider;

use super::SessionTurnPermit;

/// 会话 runner 异步结果类型。
pub type SessionRunnerFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 启动恢复报告：列出被重新 kick 的会话。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionRecoveryReport {
    /// 存在未处理 doorbell 或 pending Inbox 的会话标识（稳定排序）。
    pub sessions: Vec<String>,
}

/// 统一会话调度端口：所有会话 turn 只能经由本入口获取许可或提交唤醒。
pub trait SessionRunner: Send + Sync {
    /// 当前生效设置提供者（供通知来源构建 Hook 作用域）。
    fn settings(&self) -> &Arc<dyn SettingsProvider>;
    /// 当前 Provider（供通知 Hook 作用域识别身份）。
    fn provider(&self) -> &Arc<dyn ChatProvider>;
    /// 共享 Hook 注册表。
    fn hooks(&self) -> &Arc<HookRegistry>;
    /// 统一时钟端口。
    fn clock(&self) -> &Arc<dyn Clock>;
    /// 提交一次唤醒：持久 doorbell 幂等标记后 kick 每会话 worker。
    fn request_wake(&self, session_id: &str, source: WakeSource);
    /// 直接尝试获取单次 turn 许可（Cron 与 runner drain 共用）。
    fn try_start(
        &self,
        session_id: &str,
        source: WakeSource,
    ) -> Result<Option<SessionTurnPermit>, HarnessError>;
    /// 等待会话当前活动 turn 释放许可。
    fn wait_idle<'a>(&'a self, session_id: &'a str) -> SessionRunnerFuture<'a, ()>;
    /// 启动恢复：扫描 doorbell 与 pending Inbox 并重新 kick。
    fn recover_pending(
        &self,
    ) -> SessionRunnerFuture<'_, Result<SessionRecoveryReport, HarnessError>>;
}
