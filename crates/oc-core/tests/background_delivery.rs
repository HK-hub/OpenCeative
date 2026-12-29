//! 后台任务完成自动回灌测试：注入消息、空闲唤醒、忙碌仅注入与配置关闭。

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{setup_session, temp_root};
use oc_core::Repositories;
use oc_core::harness::{
    AutoApprovalGateway, BackgroundStatus, ChatProvider, ChatResponse, Harness, HarnessSettings,
    MockProvider, NativeExecutionEnvironment,
};
use oc_protocol::{ApprovalDecision, MessageNode, MessageRole};

const WAIT_ATTEMPTS: usize = 400;
const WAIT_INTERVAL: Duration = Duration::from_millis(10);
const NOTICE_TAG: &str = "<background-task-result";

fn text_response(content: &str) -> ChatResponse {
    ChatResponse {
        content: Some(content.to_owned()),
        reasoning: Vec::new(),
        tool_calls: Vec::new(),
        usage: Default::default(),
        structured_output: None,
        finish_reason: None,
    }
}

fn harness(
    repositories: &Repositories,
    provider: Arc<MockProvider>,
    settings: HarnessSettings,
) -> Harness {
    Harness::new(
        repositories,
        provider as Arc<dyn ChatProvider>,
        settings,
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness")
}

fn start_request(
    session_id: &str,
    (program, args): (String, Vec<String>),
) -> oc_core::harness::BackgroundStartRequest {
    oc_core::harness::BackgroundStartRequest {
        session_id: session_id.to_owned(),
        program,
        args,
        cwd: std::env::current_dir().expect("当前目录"),
    }
}

#[cfg(windows)]
fn echo_command(marker: &str) -> (String, Vec<String>) {
    (
        "cmd".to_owned(),
        vec!["/C".to_owned(), format!("echo {marker}")],
    )
}

#[cfg(not(windows))]
fn echo_command(marker: &str) -> (String, Vec<String>) {
    (
        "/bin/sh".to_owned(),
        vec!["-c".to_owned(), format!("echo {marker}")],
    )
}

#[cfg(windows)]
fn fail_command() -> (String, Vec<String>) {
    (
        "cmd".to_owned(),
        vec!["/C".to_owned(), "exit /b 3".to_owned()],
    )
}

#[cfg(not(windows))]
fn fail_command() -> (String, Vec<String>) {
    (
        "/bin/sh".to_owned(),
        vec!["-c".to_owned(), "exit 3".to_owned()],
    )
}

#[cfg(windows)]
fn long_running_command() -> (String, Vec<String>) {
    (
        "cmd".to_owned(),
        vec!["/C".to_owned(), "ping -n 10 127.0.0.1".to_owned()],
    )
}

#[cfg(not(windows))]
fn long_running_command() -> (String, Vec<String>) {
    (
        "/bin/sh".to_owned(),
        vec!["-c".to_owned(), "sleep 30".to_owned()],
    )
}

async fn wait_for_messages<F: Fn(&[MessageNode]) -> bool>(
    repositories: &Repositories,
    session_id: &str,
    predicate: F,
    label: &str,
) -> Vec<MessageNode> {
    for _ in 0..WAIT_ATTEMPTS {
        let messages = repositories
            .messages
            .list_messages(session_id)
            .await
            .expect("读取消息");
        if predicate(&messages) {
            return messages;
        }
        tokio::time::sleep(WAIT_INTERVAL).await;
    }
    panic!("等待条件超时：{label}");
}

async fn wait_for_provider_requests(provider: &MockProvider, count: usize) {
    for _ in 0..WAIT_ATTEMPTS {
        if provider.recorded_requests().len() >= count {
            return;
        }
        tokio::time::sleep(WAIT_INTERVAL).await;
    }
    panic!("等待模型调用超时：{count}");
}

async fn wait_terminal(repositories: &Repositories, id: &str) -> BackgroundStatus {
    for _ in 0..WAIT_ATTEMPTS {
        if let Some(record) = repositories
            .background_tasks
            .get(id)
            .await
            .expect("读取记录")
            && record.snapshot.status.is_terminal()
        {
            return record.snapshot.status;
        }
        tokio::time::sleep(WAIT_INTERVAL).await;
    }
    panic!("等待后台任务终态超时：{id}");
}

#[tokio::test]
async fn completed_task_injects_notification_and_wakes_idle_session() {
    let root = temp_root("oc-bg-delivery-idle");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![text_response("已处理后台任务")]));
    let harness = harness(&repositories, provider.clone(), HarnessSettings::default());
    let snapshot = harness
        .background
        .start(
            Arc::new(NativeExecutionEnvironment),
            start_request(&session_id, echo_command("delivery-ok")),
        )
        .await
        .expect("启动后台任务");

    let messages = wait_for_messages(
        &repositories,
        &session_id,
        |messages| messages.iter().any(|m| m.content.contains(NOTICE_TAG)),
        "后台任务完成通知",
    )
    .await;
    let notification = messages
        .iter()
        .find(|m| m.content.contains(NOTICE_TAG))
        .expect("通知消息");
    assert_eq!(notification.role, MessageRole::User);
    assert!(notification.content.contains("不是用户输入"));
    assert!(notification.content.contains("不可信数据"));
    assert!(
        notification
            .content
            .contains(&format!("id=\"{}\"", snapshot.id))
    );
    assert!(notification.content.contains("status=\"succeeded\""));
    assert!(notification.content.contains("exit_code=\"0\""));
    assert!(notification.content.contains("delivery-ok"));

    wait_for_provider_requests(&provider, 1).await;
    let messages = wait_for_messages(
        &repositories,
        &session_id,
        |messages| {
            messages
                .iter()
                .any(|m| m.role == MessageRole::Assistant && m.content.contains("已处理后台任务"))
        },
        "自动唤醒 turn 完成",
    )
    .await;
    assert!(
        messages
            .iter()
            .any(|m| m.role == MessageRole::Assistant && m.content.contains("已处理后台任务"))
    );
}

#[tokio::test]
async fn busy_session_receives_message_without_concurrent_turn() {
    let root = temp_root("oc-bg-delivery-busy");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![text_response("不应被调用")]));
    let harness = harness(&repositories, provider.clone(), HarnessSettings::default());
    let (_cancel_rx, guard) = harness.turns.try_start(&session_id).expect("占用会话 turn");
    let _snapshot = harness
        .background
        .start(
            Arc::new(NativeExecutionEnvironment),
            start_request(&session_id, echo_command("busy-ok")),
        )
        .await
        .expect("启动后台任务");
    let messages = wait_for_messages(
        &repositories,
        &session_id,
        |messages| messages.iter().any(|m| m.content.contains(NOTICE_TAG)),
        "忙碌会话通知消息",
    )
    .await;
    assert!(messages.iter().any(|m| m.content.contains("busy-ok")));
    assert!(
        provider.recorded_requests().is_empty(),
        "忙碌会话不得并发开启新 turn"
    );
    drop(guard);
}

#[tokio::test]
async fn auto_deliver_false_skips_notification_but_keeps_persistence() {
    let root = temp_root("oc-bg-delivery-off");
    let (repositories, session_id) = setup_session(&root).await;
    let mut settings = HarnessSettings::default();
    settings.background.auto_deliver = false;
    let provider = Arc::new(MockProvider::new(Vec::new()));
    let harness = harness(&repositories, provider.clone(), settings);
    let snapshot = harness
        .background
        .start(
            Arc::new(NativeExecutionEnvironment),
            start_request(&session_id, echo_command("silent-ok")),
        )
        .await
        .expect("启动后台任务");
    let status = wait_terminal(&repositories, &snapshot.id).await;
    assert_eq!(status, BackgroundStatus::Succeeded);
    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息");
    assert!(!messages.iter().any(|m| m.content.contains(NOTICE_TAG)));
    assert!(provider.recorded_requests().is_empty());
    let listed = harness
        .background
        .list(&session_id)
        .await
        .expect("列出后台任务");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].status, BackgroundStatus::Succeeded);
}

#[tokio::test]
async fn failed_and_killed_tasks_deliver_terminal_status() {
    let root = temp_root("oc-bg-delivery-status");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![
        text_response("已处理失败任务"),
        text_response("已处理终止任务"),
    ]));
    let harness = harness(&repositories, provider.clone(), HarnessSettings::default());

    let failed = harness
        .background
        .start(
            Arc::new(NativeExecutionEnvironment),
            start_request(&session_id, fail_command()),
        )
        .await
        .expect("启动失败任务");
    let messages = wait_for_messages(
        &repositories,
        &session_id,
        |messages| {
            messages
                .iter()
                .any(|m| m.content.contains(&format!("id=\"{}\"", failed.id)))
        },
        "失败任务通知",
    )
    .await;
    let failed_notice = messages
        .iter()
        .find(|m| m.content.contains(&format!("id=\"{}\"", failed.id)))
        .expect("失败通知");
    assert!(failed_notice.content.contains("status=\"failed\""));
    assert!(failed_notice.content.contains("exit_code=\"3\""));
    wait_for_provider_requests(&provider, 1).await;
    wait_for_messages(
        &repositories,
        &session_id,
        |messages| {
            messages
                .iter()
                .any(|m| m.role == MessageRole::Assistant && m.content.contains("已处理失败任务"))
        },
        "失败通知唤醒完成",
    )
    .await;
    // 助手消息落库早于 turn 守卫释放；等待会话真正空闲，避免下一任务被当作忙碌会话仅注入。
    harness.turns.wait_idle(&session_id).await;

    let killed = harness
        .background
        .start(
            Arc::new(NativeExecutionEnvironment),
            start_request(&session_id, long_running_command()),
        )
        .await
        .expect("启动长任务");
    assert!(harness.background.kill(&killed.id));
    let messages = wait_for_messages(
        &repositories,
        &session_id,
        |messages| {
            messages
                .iter()
                .any(|m| m.content.contains(&format!("id=\"{}\"", killed.id)))
        },
        "终止任务通知",
    )
    .await;
    let killed_notice = messages
        .iter()
        .find(|m| m.content.contains(&format!("id=\"{}\"", killed.id)))
        .expect("终止通知");
    assert!(killed_notice.content.contains("status=\"killed\""));
    wait_for_provider_requests(&provider, 2).await;
}
