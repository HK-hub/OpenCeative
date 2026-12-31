//! 外层唤醒总线实现：会话单活许可、注入/Inbox turn 执行与统一遥测。

use std::sync::Arc;

use oc_protocol::TurnStartResult;
use tokio::sync::watch;

use crate::harness::error::HarnessError;
use crate::harness::hooks::HookRegistry;
use crate::harness::provider::ChatProvider;
use crate::harness::settings::SettingsProvider;
use crate::harness::telemetry::TelemetrySink;
use crate::harness::tools::ToolRegistry;

use super::super::factory::AgentLoopFactory;
use super::super::turn_registry::{TurnGuard, TurnRegistry};

const WAKE_STARTED_METRIC: &str = "wake.started";
const WAKE_SKIPPED_BUSY_METRIC: &str = "wake.skipped_busy";
const WAKE_COMPLETED_METRIC: &str = "wake.completed";
const WAKE_FAILED_METRIC: &str = "wake.failed";
const SOURCE_ATTR: &str = "source";

/// 外层唤醒来源；用于策略选择、日志与遥测属性（低基数）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WakeSource {
    /// 持久化用户 Inbox 批次。
    Inbox,
    /// 后台任务完成通知。
    Background,
    /// 子代理完成/通知。
    Subagent,
    /// Agent Teams 消息投递。
    Team,
    /// Cron 定时任务。
    Cron,
    /// 用户回答问题后的恢复续跑。
    QuestionResume,
}

impl WakeSource {
    /// 稳定小写标识（用于遥测与诊断）。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Inbox => "inbox",
            Self::Background => "background",
            Self::Subagent => "subagent",
            Self::Team => "team",
            Self::Cron => "cron",
            Self::QuestionResume => "question_resume",
        }
    }
}

/// 会话单活 turn 许可；持有 [`TurnGuard`]，析构自动释放。
///
/// 调用方必须通过 [`Self::run_injected`] 或 [`Self::run_inbox`] 消费许可，
/// 不要在持有期间跨长期等待阻塞其他唤醒。
pub struct SessionTurnPermit {
    factory: Arc<AgentLoopFactory>,
    telemetry: Arc<dyn TelemetrySink>,
    source: WakeSource,
    session_id: String,
    cancel: watch::Receiver<bool>,
    guard: TurnGuard,
}

impl SessionTurnPermit {
    /// 运行一次注入 turn（调用方已把通知/团队/定时消息写入会话消息流）。
    pub async fn run_injected(self) -> Result<TurnStartResult, HarnessError> {
        self.run(false).await
    }

    /// 运行一次 Inbox 批次 turn（开始事务内重新选择批次并原子投递）。
    pub async fn run_inbox(self) -> Result<TurnStartResult, HarnessError> {
        self.run(true).await
    }

    async fn run(self, inbox: bool) -> Result<TurnStartResult, HarnessError> {
        let Self {
            factory,
            telemetry,
            source,
            session_id,
            cancel,
            guard,
        } = self;
        let driver = factory.build_default();
        let result = if inbox {
            driver.run_inbox_turn(&session_id, cancel).await
        } else {
            driver.run_injected_turn(&session_id, cancel).await
        };
        let attrs = [(SOURCE_ATTR, source.as_str())];
        match &result {
            Ok(_) => telemetry.counter(WAKE_COMPLETED_METRIC, 1, &attrs),
            Err(_) => telemetry.counter(WAKE_FAILED_METRIC, 1, &attrs),
        }
        drop(guard);
        result
    }
}

/// 外层策略总线：统一外层唤醒的许可、优先级语义与 loop 构造。
#[derive(Clone)]
pub struct OuterPolicyBus {
    factory: Arc<AgentLoopFactory>,
    turns: Arc<TurnRegistry>,
    telemetry: Arc<dyn TelemetrySink>,
}

impl OuterPolicyBus {
    /// 以统一工厂、会话单活注册表与遥测创建总线。
    pub fn new(
        factory: Arc<AgentLoopFactory>,
        turns: Arc<TurnRegistry>,
        telemetry: Arc<dyn TelemetrySink>,
    ) -> Self {
        Self {
            factory,
            turns,
            telemetry,
        }
    }

    /// 当前运行期设置提供者（由统一工厂暴露）。
    pub fn settings(&self) -> &Arc<dyn SettingsProvider> {
        self.factory.settings()
    }

    /// 共享 Hook 注册表。
    pub fn hooks(&self) -> &Arc<HookRegistry> {
        self.factory.hooks()
    }

    /// 当前 Provider。
    pub fn provider(&self) -> &Arc<dyn ChatProvider> {
        self.factory.provider()
    }

    /// 默认工具注册表。
    pub fn tools(&self) -> &Arc<dyn ToolRegistry> {
        self.factory.tools()
    }

    /// 尝试获取会话单活 turn 许可；会话忙碌时返回 `None` 并记录 `wake.skipped_busy`。
    pub async fn try_start(
        &self,
        session_id: &str,
        source: WakeSource,
    ) -> Result<Option<SessionTurnPermit>, HarnessError> {
        let attrs = [(SOURCE_ATTR, source.as_str())];
        match self.turns.try_start(session_id) {
            Ok((cancel, guard)) => {
                self.telemetry.counter(WAKE_STARTED_METRIC, 1, &attrs);
                Ok(Some(SessionTurnPermit {
                    factory: Arc::clone(&self.factory),
                    telemetry: Arc::clone(&self.telemetry),
                    source,
                    session_id: session_id.to_owned(),
                    cancel,
                    guard,
                }))
            }
            Err(HarnessError::ActiveTurnExists) => {
                self.telemetry.counter(WAKE_SKIPPED_BUSY_METRIC, 1, &attrs);
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    /// 等待会话空闲。
    pub async fn wait_idle(&self, session_id: &str) {
        self.turns.wait_idle(session_id).await;
    }

    /// 异步唤醒：消息已持久化后调用；会话空闲则立即运行注入 turn，忙碌则跳过
    /// （消息由当前/下一次模型步或后续唤醒消费），不阻塞调用方。
    pub fn request_wake(self: &Arc<Self>, session_id: impl Into<String>, source: WakeSource) {
        let session_id = session_id.into();
        let bus = Arc::clone(self);
        drop(tokio::spawn(async move {
            match bus.try_start(&session_id, source).await {
                Ok(Some(permit)) => {
                    if let Err(error) = permit.run_injected().await {
                        tracing::warn!(
                            error = %error,
                            session_id = %session_id,
                            source = source.as_str(),
                            "外层唤醒 turn 执行失败"
                        );
                    }
                }
                Ok(None) => {}
                Err(error) => {
                    tracing::warn!(
                        error = %error,
                        session_id = %session_id,
                        source = source.as_str(),
                        "外层唤醒无法登记会话 turn"
                    );
                }
            }
        }));
    }
}
