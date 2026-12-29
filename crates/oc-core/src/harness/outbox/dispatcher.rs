//! 默认 Outbox 分发器：到期事件路由、指数退避重试、死信与遥测。

use std::sync::{Arc, PoisonError, RwLock};

use crate::domain::repositories::OutboxRepository;
use crate::harness::clock::Clock;
use crate::harness::telemetry::TelemetrySink;

use super::error::OutboxError;
use super::ports::{OutboxDispatcher, OutboxFuture, OutboxHandler};
use super::settings::OutboxSettings;
use super::types::OutboxDispatchReport;

const DISPATCHED_METRIC: &str = "outbox.dispatched";
const RETRIED_METRIC: &str = "outbox.retried";
const DEAD_METRIC: &str = "outbox.dead";
const UNKNOWN_TOPIC_METRIC: &str = "outbox.unknown_topic";
const TOPIC_ATTR: &str = "topic";

/// 默认 Outbox 分发器：单进程轮询，SQLite 行状态驱动重试与死信。
pub struct DefaultOutboxDispatcher {
    repository: Arc<dyn OutboxRepository>,
    settings: OutboxSettings,
    clock: Arc<dyn Clock>,
    telemetry: Arc<dyn TelemetrySink>,
    handlers: RwLock<Vec<Arc<dyn OutboxHandler>>>,
}

impl DefaultOutboxDispatcher {
    /// 创建分发器；设置范围非法时返回 [`OutboxError::InvalidSettings`]。
    pub fn new(
        repository: Arc<dyn OutboxRepository>,
        settings: OutboxSettings,
        clock: Arc<dyn Clock>,
        telemetry: Arc<dyn TelemetrySink>,
        handlers: Vec<Arc<dyn OutboxHandler>>,
    ) -> Result<Self, OutboxError> {
        settings.validate().map_err(OutboxError::InvalidSettings)?;
        Ok(Self {
            repository,
            settings,
            clock,
            telemetry,
            handlers: RwLock::new(handlers),
        })
    }

    fn matching_handlers(&self, topic: &str) -> Vec<Arc<dyn OutboxHandler>> {
        self.handlers
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|handler| handler.handles(topic))
            .cloned()
            .collect()
    }

    async fn dispatch_event(
        &self,
        event: crate::domain::models::OutboxEvent,
        now_ms: u64,
        report: &mut OutboxDispatchReport,
    ) -> Result<(), OutboxError> {
        let handlers = self.matching_handlers(&event.topic);
        if handlers.is_empty() {
            self.repository.mark_dispatched(event.id, now_ms).await?;
            self.telemetry.counter(
                UNKNOWN_TOPIC_METRIC,
                1,
                &[(TOPIC_ATTR, event.topic.as_str())],
            );
            tracing::warn!(
                event_id = event.id,
                topic = %event.topic,
                "Outbox 事件没有匹配处理器，已标记处理"
            );
            report.ignored += 1;
            return Ok(());
        }
        let mut failure = None;
        for handler in handlers {
            if let Err(error) = handler.handle(event.clone()).await {
                failure = Some((handler.name(), error));
                break;
            }
        }
        match failure {
            None => {
                self.repository.mark_dispatched(event.id, now_ms).await?;
                self.telemetry
                    .counter(DISPATCHED_METRIC, 1, &[(TOPIC_ATTR, event.topic.as_str())]);
                report.dispatched += 1;
            }
            Some((handler, error)) => {
                self.record_failure(&event, handler, error.message(), now_ms, report)
                    .await?;
            }
        }
        Ok(())
    }

    async fn record_failure(
        &self,
        event: &crate::domain::models::OutboxEvent,
        handler: &'static str,
        message: &str,
        now_ms: u64,
        report: &mut OutboxDispatchReport,
    ) -> Result<(), OutboxError> {
        let attempts = event.attempts.saturating_add(1);
        let max_attempts = u32::try_from(self.settings.max_attempts).unwrap_or(u32::MAX);
        if attempts >= max_attempts {
            self.repository
                .mark_dead(event.id, attempts, now_ms, message)
                .await?;
            self.telemetry
                .counter(DEAD_METRIC, 1, &[(TOPIC_ATTR, event.topic.as_str())]);
            tracing::warn!(
                event_id = event.id,
                topic = %event.topic,
                handler,
                attempts,
                error = message,
                "Outbox 事件达到最大尝试次数，进入死信"
            );
            report.dead_lettered += 1;
            return Ok(());
        }
        let delay_ms = retry_delay_ms(&self.settings, attempts);
        let available_at_ms = now_ms.saturating_add(delay_ms);
        self.repository
            .mark_retry(event.id, attempts, available_at_ms, message)
            .await?;
        self.telemetry
            .counter(RETRIED_METRIC, 1, &[(TOPIC_ATTR, event.topic.as_str())]);
        tracing::warn!(
            event_id = event.id,
            topic = %event.topic,
            handler,
            attempts,
            available_at_ms,
            error = message,
            "Outbox 事件投递失败，已安排重试"
        );
        report.retried += 1;
        Ok(())
    }
}

impl OutboxDispatcher for DefaultOutboxDispatcher {
    fn register_handler(&self, handler: Arc<dyn OutboxHandler>) {
        self.handlers
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .push(handler);
    }

    fn dispatch_once(&self) -> OutboxFuture<'_, Result<OutboxDispatchReport, OutboxError>> {
        Box::pin(async move {
            let now_ms = self.clock.now_ms();
            let limit = u32::try_from(self.settings.batch_size).unwrap_or(u32::MAX);
            let due = self.repository.list_due(now_ms, limit).await?;
            let mut report = OutboxDispatchReport::default();
            for event in due {
                self.dispatch_event(event, now_ms, &mut report).await?;
            }
            Ok(report)
        })
    }
}

/// 计算第 `attempts` 次失败后的指数退避（`base * 2^(attempts-1)`，封顶 `retry_max_delay_ms`）。
pub(crate) fn retry_delay_ms(settings: &OutboxSettings, attempts: u32) -> u64 {
    let exponent = attempts.saturating_sub(1).min(30);
    let multiplier = 1_u64.checked_shl(exponent).unwrap_or(u64::MAX);
    settings
        .retry_base_delay_ms
        .saturating_mul(multiplier)
        .min(settings.retry_max_delay_ms)
}
