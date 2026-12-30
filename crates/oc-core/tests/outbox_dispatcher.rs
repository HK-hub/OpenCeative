//! Outbox 集成测试：仓储状态、分发重试/死信、配置变更订阅、worker 生命周期与配置解析。

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use oc_core::config_system::{
    ConfigScopeType, ConfigService, ConfigWrite, DefaultConfigValidator, EffectiveScope,
    KEY_OUTBOX_BATCH_SIZE, KEY_OUTBOX_POLL_INTERVAL_MS, KEY_OUTBOX_RETRY_BASE_DELAY_MS,
    KEY_OUTBOX_RETRY_MAX_DELAY_MS,
};
use oc_core::domain::models::OutboxEvent;
use oc_core::harness::outbox::{
    DefaultOutboxDispatcher, OutboxDispatcher, OutboxFuture, OutboxHandler, OutboxHandlerError,
    OutboxSettings, run_outbox_worker,
};
use oc_core::harness::{InMemoryTelemetry, ManualClock};
use oc_core::{CoreService, Repositories, RuntimeConfig, SqliteDatabase};
use serde_json::{Value, json};

const CONFIG_KEY: &str = "harness.auto_compact";
const CONFIG_TOPIC: &str = "config.changed";

struct RecordingHandler {
    name: &'static str,
    topic: &'static str,
    seen: Mutex<Vec<i64>>,
    fail_times: AtomicUsize,
}

impl RecordingHandler {
    fn ok(name: &'static str, topic: &'static str) -> Arc<Self> {
        Arc::new(Self {
            name,
            topic,
            seen: Mutex::new(Vec::new()),
            fail_times: AtomicUsize::new(0),
        })
    }

    fn failing(name: &'static str, topic: &'static str, times: usize) -> Arc<Self> {
        Arc::new(Self {
            name,
            topic,
            seen: Mutex::new(Vec::new()),
            fail_times: AtomicUsize::new(times),
        })
    }

    fn seen(&self) -> Vec<i64> {
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl OutboxHandler for RecordingHandler {
    fn name(&self) -> &'static str {
        self.name
    }

    fn handles(&self, topic: &str) -> bool {
        topic == self.topic
    }

    fn handle(&self, event: OutboxEvent) -> OutboxFuture<'_, Result<(), OutboxHandlerError>> {
        Box::pin(async move {
            self.seen
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(event.id);
            let remaining = self.fail_times.load(Ordering::SeqCst);
            if remaining > 0 {
                self.fail_times.fetch_sub(1, Ordering::SeqCst);
                return Err(OutboxHandlerError::new(format!("boom\n剩余 {remaining}")));
            }
            Ok(())
        })
    }
}

async fn memory_repositories() -> Repositories {
    SqliteDatabase::open_in_memory()
        .await
        .expect("打开内存库")
        .repositories()
}

async fn add_config_event(repositories: &Repositories, value: Value) -> i64 {
    repositories
        .configs
        .set_value(ConfigWrite {
            config_key: CONFIG_KEY.to_owned(),
            scope_type: ConfigScopeType::User,
            scope_id: String::new(),
            value,
            expected_version: None,
            actor: "outbox-test".to_owned(),
            reason: None,
        })
        .await
        .expect("写入配置并生成 outbox 事件");
    repositories
        .outbox
        .list_due(0, 10)
        .await
        .expect("读取 due outbox")
        .last()
        .expect("应存在 outbox 事件")
        .id
}

#[tokio::test]
async fn config_change_dispatches_through_core_service_to_subscriber() {
    let repositories = memory_repositories().await;
    let service = CoreService::new(repositories.clone(), "token", "test").expect("创建服务");
    let mut subscription = service.subscribe_config_changes();
    let id = add_config_event(&repositories, json!(false)).await;

    let report = service.dispatch_outbox_once().await.expect("分发 outbox");
    assert_eq!(report.dispatched, 1);
    assert_eq!(report.processed(), 1);
    assert_eq!(report.retried, 0);

    let event = subscription.try_recv().expect("订阅者应收到配置变更");
    assert_eq!(event.id, id);
    assert_eq!(event.topic, CONFIG_TOPIC);
    assert_eq!(event.payload["config_key"], CONFIG_KEY);
    assert_eq!(event.payload["value"], false);
    assert_eq!(event.payload["version"], 1);

    let stored = repositories
        .outbox
        .get(id)
        .await
        .expect("读取 outbox")
        .expect("记录存在");
    assert!(stored.dispatched_at_ms.is_some());
    assert!(stored.dead_at_ms.is_none());
    assert!(
        repositories
            .outbox
            .list_due(u64::MAX, 10)
            .await
            .expect("查询 due")
            .is_empty()
    );
    assert_eq!(
        service
            .dispatch_outbox_once()
            .await
            .expect("再次分发")
            .processed(),
        0
    );
}

#[tokio::test]
async fn dispatcher_retries_with_backoff_then_dead_letters() {
    let repositories = memory_repositories().await;
    let id = add_config_event(&repositories, json!(false)).await;
    let clock = Arc::new(ManualClock::new(10_000));
    let settings = OutboxSettings {
        max_attempts: 2,
        retry_base_delay_ms: 500,
        retry_max_delay_ms: 10_000,
        ..OutboxSettings::default()
    };
    let handler = RecordingHandler::failing("always", CONFIG_TOPIC, 100);
    let dispatcher = DefaultOutboxDispatcher::new(
        repositories.outbox.clone(),
        settings,
        clock.clone(),
        Arc::new(InMemoryTelemetry::new()),
        vec![handler.clone()],
    )
    .expect("创建分发器");

    let first = dispatcher.dispatch_once().await.expect("第一次分发");
    assert_eq!(
        (first.dispatched, first.retried, first.dead_lettered),
        (0, 1, 0)
    );
    let stored = repositories
        .outbox
        .get(id)
        .await
        .expect("读取")
        .expect("存在");
    assert_eq!(stored.attempts, 1);
    assert_eq!(stored.available_at_ms, 10_500);
    let error = stored.last_error.expect("错误摘要");
    assert!(error.contains("boom"));
    assert!(!error.contains('\n'));
    assert!(
        repositories
            .outbox
            .list_due(10_499, 10)
            .await
            .expect("未到期")
            .is_empty()
    );
    assert_eq!(
        repositories
            .outbox
            .list_due(10_500, 10)
            .await
            .expect("到期")
            .len(),
        1
    );

    clock.advance_ms(500);
    let second = dispatcher.dispatch_once().await.expect("第二次分发");
    assert_eq!(
        (second.dispatched, second.retried, second.dead_lettered),
        (0, 0, 1)
    );
    let stored = repositories
        .outbox
        .get(id)
        .await
        .expect("读取")
        .expect("存在");
    assert_eq!(stored.attempts, 2);
    assert_eq!(stored.dead_at_ms, Some(10_500));
    assert!(stored.dispatched_at_ms.is_none());
    assert!(
        repositories
            .outbox
            .list_due(u64::MAX, 10)
            .await
            .expect("死信不再 due")
            .is_empty()
    );
    assert_eq!(
        dispatcher
            .dispatch_once()
            .await
            .expect("第三次")
            .processed(),
        0
    );
    assert_eq!(handler.seen(), vec![id, id]);
}

#[tokio::test]
async fn dispatcher_invokes_all_handlers_and_ignores_unknown_topic() {
    let repositories = memory_repositories().await;
    let id = add_config_event(&repositories, json!(false)).await;
    let first = RecordingHandler::ok("first", CONFIG_TOPIC);
    let second = RecordingHandler::ok("second", CONFIG_TOPIC);
    let dispatcher = DefaultOutboxDispatcher::new(
        repositories.outbox.clone(),
        OutboxSettings::default(),
        Arc::new(ManualClock::new(0)),
        Arc::new(InMemoryTelemetry::new()),
        vec![first.clone(), second.clone()],
    )
    .expect("创建分发器");
    let report = dispatcher.dispatch_once().await.expect("分发");
    assert_eq!(report.dispatched, 1);
    assert_eq!(first.seen(), vec![id]);
    assert_eq!(second.seen(), vec![id]);

    let repositories = memory_repositories().await;
    let id = add_config_event(&repositories, json!(true)).await;
    let dispatcher = DefaultOutboxDispatcher::new(
        repositories.outbox.clone(),
        OutboxSettings::default(),
        Arc::new(ManualClock::new(0)),
        Arc::new(InMemoryTelemetry::new()),
        Vec::new(),
    )
    .expect("创建空分发器");
    let report = dispatcher.dispatch_once().await.expect("未知 topic 分发");
    assert_eq!(report.ignored, 1);
    let stored = repositories
        .outbox
        .get(id)
        .await
        .expect("读取")
        .expect("存在");
    assert!(stored.dispatched_at_ms.is_some());
}

#[tokio::test]
async fn worker_dispatches_due_events_and_exits_on_shutdown() {
    let repositories = memory_repositories().await;
    let id = add_config_event(&repositories, json!(false)).await;
    let handler = RecordingHandler::ok("worker", CONFIG_TOPIC);
    let dispatcher: Arc<dyn OutboxDispatcher> = Arc::new(
        DefaultOutboxDispatcher::new(
            repositories.outbox.clone(),
            OutboxSettings::default(),
            Arc::new(ManualClock::new(0)),
            Arc::new(InMemoryTelemetry::new()),
            vec![handler.clone()],
        )
        .expect("创建分发器"),
    );
    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    let worker = tokio::spawn(run_outbox_worker(dispatcher, 20, shutdown_rx, None));
    for _ in 0..100 {
        if handler.seen() == vec![id] {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(handler.seen(), vec![id], "worker 应投递到期事件");
    shutdown_tx.send(true).expect("发送关闭信号");
    tokio::time::timeout(Duration::from_secs(2), worker)
        .await
        .expect("worker 应及时退出")
        .expect("worker 不应 panic");
}

#[tokio::test]
async fn runtime_config_resolves_outbox_settings_and_rejects_invalid_values() {
    let repositories = memory_repositories().await;
    let config = ConfigService::new(
        repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    );
    let defaults = RuntimeConfig::resolve(&config, &EffectiveScope::default())
        .await
        .expect("默认配置");
    assert_eq!(defaults.settings.outbox, OutboxSettings::default());

    for (key, value) in [
        (KEY_OUTBOX_BATCH_SIZE, json!(8)),
        (KEY_OUTBOX_POLL_INTERVAL_MS, json!(2_500)),
    ] {
        config
            .set(ConfigWrite {
                config_key: key.to_owned(),
                scope_type: ConfigScopeType::User,
                scope_id: String::new(),
                value,
                expected_version: None,
                actor: "outbox-test".to_owned(),
                reason: None,
            })
            .await
            .expect("写入 outbox 覆盖");
    }
    let overridden = RuntimeConfig::resolve(&config, &EffectiveScope::default())
        .await
        .expect("覆盖后配置");
    assert_eq!(overridden.settings.outbox.batch_size, 8);
    assert_eq!(overridden.settings.outbox.poll_interval_ms, 2_500);

    let invalid = config
        .set(ConfigWrite {
            config_key: KEY_OUTBOX_BATCH_SIZE.to_owned(),
            scope_type: ConfigScopeType::User,
            scope_id: String::new(),
            value: json!(0),
            expected_version: None,
            actor: "outbox-test".to_owned(),
            reason: None,
        })
        .await;
    assert!(invalid.is_err(), "0 批量必须被配置校验拒绝");

    for (key, value) in [
        (KEY_OUTBOX_RETRY_BASE_DELAY_MS, json!(2_000)),
        (KEY_OUTBOX_RETRY_MAX_DELAY_MS, json!(1_000)),
    ] {
        config
            .set(ConfigWrite {
                config_key: key.to_owned(),
                scope_type: ConfigScopeType::User,
                scope_id: String::new(),
                value,
                expected_version: None,
                actor: "outbox-test".to_owned(),
                reason: None,
            })
            .await
            .expect("写入退避覆盖");
    }
    assert!(
        RuntimeConfig::resolve(&config, &EffectiveScope::default())
            .await
            .is_err(),
        "基础退避大于最大退避必须被跨字段校验拒绝"
    );
}
