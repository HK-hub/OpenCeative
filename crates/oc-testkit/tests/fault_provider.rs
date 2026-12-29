//! Provider 故障注入集成测试：限流重试、5xx 耗尽、超时、流中断恢复与挂起取消。

mod support;

use std::sync::Arc;

use oc_core::harness::{
    ChatProvider, ExponentialBackoffRetry, HarnessError, HarnessSettings, ManualClock,
    MockProvider, ProviderError, RecoverySettings, RetryingProvider, StateMachineAgentLoop,
};
use oc_protocol::{EventKind, MessageRole, TurnResultStatus};
use oc_testkit::{
    FaultInjectingProvider, ProviderFault, TestDir, Trigger, assert_contiguous_event_seq,
    count_events, last_event,
};

const PROMPT: &str = "请回答";

fn retry_once(inner: Arc<dyn ChatProvider>) -> Arc<dyn ChatProvider> {
    let policy = ExponentialBackoffRetry {
        max_attempts: 1,
        base_delay_ms: 0,
        max_delay_ms: 0,
    };
    Arc::new(RetryingProvider::new(
        inner,
        Arc::new(policy),
        Arc::new(ManualClock::new(0)),
    ))
}

async fn run_turn(
    driver: &StateMachineAgentLoop,
    session_id: &str,
) -> Result<oc_protocol::TurnStartResult, HarnessError> {
    let (_tx, cancel) = tokio::sync::watch::channel(false);
    driver.run_turn(session_id, PROMPT.to_owned(), cancel).await
}

#[tokio::test]
async fn rate_limited_provider_is_retried_and_turn_completes() {
    let dir = TestDir::new("fault-rate-limit").expect("创建测试目录");
    let (repos, session) = support::session(dir.path()).await;
    let inner = Arc::new(MockProvider::new(vec![support::final_response(
        "限流后成功",
    )]));
    let faulty = Arc::new(FaultInjectingProvider::new(
        inner,
        Trigger::Once(1),
        ProviderFault::rate_limited(Some(0)),
    ));
    let provider = retry_once(faulty.clone() as Arc<dyn ChatProvider>);
    let driver = support::build_code_loop(&repos, provider, support::settings());

    let result = run_turn(&driver, &session).await.expect("重试后应完成");
    assert_eq!(result.status, TurnResultStatus::Completed);
    assert_eq!(result.final_response, "限流后成功");
    assert_eq!(faulty.injector().calls(), 2);
    assert_eq!(faulty.injector().injections(), 1);

    let events = support::events(&repos, &session).await;
    assert_contiguous_event_seq(&events);
    assert_eq!(count_events(&events, EventKind::TurnCompleted), 1);
    let messages = support::messages(&repos, &session).await;
    let assistant: Vec<_> = messages
        .iter()
        .filter(|message| message.role == MessageRole::Assistant)
        .collect();
    assert_eq!(assistant.len(), 1);
    assert_eq!(assistant[0].content, "限流后成功");
}

#[tokio::test]
async fn server_error_exhausts_retries_and_fails_turn_without_assistant_message() {
    let dir = TestDir::new("fault-5xx").expect("创建测试目录");
    let (repos, session) = support::session(dir.path()).await;
    let inner = Arc::new(MockProvider::new(vec![support::final_response("不可达")]));
    let faulty = Arc::new(FaultInjectingProvider::new(
        inner,
        Trigger::First(2),
        ProviderFault::http_status(503, "注入的 503"),
    ));
    let provider = retry_once(faulty.clone() as Arc<dyn ChatProvider>);
    let driver = support::build_code_loop(&repos, provider, support::settings());

    let error = run_turn(&driver, &session)
        .await
        .expect_err("重试耗尽应失败");
    assert!(
        matches!(
            &error,
            HarnessError::Provider(ProviderError::HttpStatus { status: 503, .. })
        ),
        "实际错误：{error}"
    );
    assert_eq!(faulty.injector().calls(), 2);
    assert_eq!(faulty.injector().injections(), 2);

    let messages = support::messages(&repos, &session).await;
    assert_eq!(support::count_role(&messages, MessageRole::User), 1);
    assert_eq!(
        support::count_role(&messages, MessageRole::Assistant),
        0,
        "失败不应写入半截助手消息"
    );
    let events = support::events(&repos, &session).await;
    assert_contiguous_event_seq(&events);
    assert_eq!(count_events(&events, EventKind::AssistantMessage), 0);
    assert_eq!(count_events(&events, EventKind::TurnFailed), 1);
    let failed = last_event(&events, EventKind::TurnFailed).expect("应有 TurnFailed 事件");
    assert_eq!(failed.payload["reason"], "provider_transient");
}

#[tokio::test]
async fn timeout_fault_fails_turn_safely_with_stable_failure_code() {
    let dir = TestDir::new("fault-timeout").expect("创建测试目录");
    let (repos, session) = support::session(dir.path()).await;
    let inner = Arc::new(MockProvider::new(vec![support::final_response("不可达")]));
    let faulty = Arc::new(FaultInjectingProvider::new(
        inner,
        Trigger::Always,
        ProviderFault::timeout(),
    ));
    let driver = support::build_code_loop(
        &repos,
        faulty.clone() as Arc<dyn ChatProvider>,
        support::settings(),
    );

    let error = run_turn(&driver, &session).await.expect_err("超时失败");
    assert!(
        matches!(&error, HarnessError::Provider(ProviderError::Timeout(_))),
        "实际错误：{error}"
    );
    assert_eq!(faulty.injector().calls(), 1);
    assert_eq!(faulty.injector().injections(), 1);

    let messages = support::messages(&repos, &session).await;
    assert_eq!(support::count_role(&messages, MessageRole::User), 1);
    assert_eq!(support::count_role(&messages, MessageRole::Assistant), 0);
    let events = support::events(&repos, &session).await;
    assert_contiguous_event_seq(&events);
    assert_eq!(count_events(&events, EventKind::AssistantMessage), 0);
    let failed = last_event(&events, EventKind::TurnFailed).expect("应有 TurnFailed 事件");
    assert_eq!(failed.payload["reason"], "provider_timeout");
}

#[tokio::test]
async fn stream_abort_is_recovered_once_without_duplicate_assistant_text() {
    let dir = TestDir::new("fault-stream-abort").expect("创建测试目录");
    let (repos, session) = support::session(dir.path()).await;
    let inner = Arc::new(MockProvider::new(vec![
        support::final_response("完整答案"),
        support::final_response("完整答案"),
    ]));
    let faulty = Arc::new(FaultInjectingProvider::new(
        inner,
        Trigger::Once(1),
        ProviderFault::AbortStreamAfter { events: 2 },
    ));
    let recovery = RecoverySettings {
        max_stream_retries: 1,
        retry_base_delay_ms: 50,
        retry_max_delay_ms: 50,
        ..RecoverySettings::default()
    };
    let settings = HarnessSettings {
        recovery,
        ..support::settings()
    };
    let driver =
        support::build_code_loop(&repos, faulty.clone() as Arc<dyn ChatProvider>, settings);

    let result = run_turn(&driver, &session)
        .await
        .expect("流中断恢复后应完成");
    assert_eq!(result.status, TurnResultStatus::Completed);
    assert_eq!(result.final_response, "完整答案");
    assert_eq!(faulty.injector().calls(), 2);
    assert_eq!(faulty.injector().injections(), 1);

    let events = support::events(&repos, &session).await;
    assert_contiguous_event_seq(&events);
    assert_eq!(count_events(&events, EventKind::RecoveryAttempted), 1);
    let messages = support::messages(&repos, &session).await;
    let assistant: Vec<_> = messages
        .iter()
        .filter(|message| message.role == MessageRole::Assistant)
        .collect();
    assert_eq!(assistant.len(), 1, "流中断的半截输出不得落库");
    assert_eq!(assistant[0].content, "完整答案");
}

#[tokio::test]
async fn hung_provider_can_be_cancelled_without_assistant_message() {
    let dir = TestDir::new("fault-hang").expect("创建测试目录");
    let (repos, session) = support::session(dir.path()).await;
    let faulty = Arc::new(FaultInjectingProvider::new(
        Arc::new(MockProvider::new(Vec::new())),
        Trigger::Always,
        ProviderFault::Hang,
    ));
    let driver = support::build_code_loop(
        &repos,
        faulty.clone() as Arc<dyn ChatProvider>,
        support::settings(),
    );
    let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let task_driver = driver.clone();
    let task_session = session.clone();
    let task = tokio::spawn(async move {
        task_driver
            .run_turn(&task_session, PROMPT.to_owned(), cancel_rx)
            .await
    });
    faulty.entered().await;
    cancel_tx.send(true).expect("发送取消信号");
    let result = task.await.expect("任务不应 panic").expect("取消应返回结果");

    assert_eq!(result.status, TurnResultStatus::Cancelled);
    assert_eq!(result.final_response, "");
    assert_eq!(faulty.injector().calls(), 1);
    assert_eq!(faulty.injector().injections(), 1);
    let messages = support::messages(&repos, &session).await;
    assert_eq!(support::count_role(&messages, MessageRole::User), 1);
    assert_eq!(support::count_role(&messages, MessageRole::Assistant), 0);
    let events = support::events(&repos, &session).await;
    assert_contiguous_event_seq(&events);
    assert_eq!(count_events(&events, EventKind::TurnCancelled), 1);
    assert_eq!(count_events(&events, EventKind::AssistantMessage), 0);
}
