//! 会话 Inbox 投递边界测试：steer、send_now、Stop/Failed 暂停、重启恢复。

mod common;

use std::sync::Arc;

use common::goal_support::{call_rpc, claim};
use common::harness_support::{final_response, tool_response};
use common::subagent_support::{RoutingProvider, message_text, wait_until};
use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::domain::repositories::{InboxEnqueue, InboxPauseReason, InboxPriority};
use oc_core::harness::MockProvider;
use oc_core::{CoreService, SqliteDatabase};
use oc_protocol::{
    InboxDelivery, InboxEnqueueParams, InboxListParams, InboxListResult, InboxResumeParams,
    InboxSendNowParams, TurnCancelParams, TurnStartParams, methods, tools,
};
use tokio::sync::Notify;

async fn submit_turn(
    service: &CoreService,
    state: &mut oc_core::ConnectionState,
    id: i64,
    session_id: &str,
    epoch: u64,
    prompt: &str,
) -> oc_protocol::RpcResponse {
    call_rpc(
        service,
        state,
        id,
        methods::TURN_SUBMIT,
        serde_json::to_value(TurnStartParams {
            session_id: session_id.to_owned(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            prompt: prompt.to_owned(),
            attachments: Vec::new(),
        })
        .expect("参数"),
    )
    .await
}

async fn enqueue_rpc(
    service: &CoreService,
    state: &mut oc_core::ConnectionState,
    id: i64,
    session_id: &str,
    epoch: u64,
    content: &str,
    delivery: InboxDelivery,
) -> oc_protocol::RpcResponse {
    call_rpc(
        service,
        state,
        id,
        methods::SESSION_INBOX_ENQUEUE,
        serde_json::to_value(InboxEnqueueParams {
            session_id: session_id.to_owned(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            content: content.to_owned(),
            attachments: Vec::new(),
            delivery,
            client_request_id: None,
        })
        .expect("参数"),
    )
    .await
}

fn user_messages(messages: &[oc_protocol::MessageNode]) -> Vec<&str> {
    messages
        .iter()
        .filter(|message| message.role == oc_protocol::MessageRole::User)
        .map(|message| message.content.as_str())
        .collect()
}

#[tokio::test]
async fn steer_is_delivered_only_after_tool_batch_at_next_model_boundary() {
    let root = temp_root("oc-inbox-steer");
    let (repositories, session_id) = setup_session(&root).await;
    let release = Arc::new(Notify::new());
    let provider = Arc::new(RoutingProvider::new(vec![
        (
            "父请求",
            tool_response("call_ls", tools::LIST_DIR, r#"{"path":"."}"#),
        ),
        ("steer-msg", final_response("已处理 steer")),
    ]));
    provider.block_on("父请求", Arc::clone(&release));
    let service = CoreService::with_provider(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "test",
        Arc::clone(&provider) as Arc<dyn oc_core::harness::ChatProvider>,
    )
    .expect("CoreService");
    let mut state = initialized_state(&service).await;
    let epoch = claim(&repositories, &session_id, "client-a").await;
    assert!(
        submit_turn(&service, &mut state, 1, &session_id, epoch, "父请求")
            .await
            .error
            .is_none()
    );
    wait_until(2_000, || async { provider.requests().len() == 1 }).await;
    let enqueued = enqueue_rpc(
        &service,
        &mut state,
        2,
        &session_id,
        epoch,
        "steer-msg 请优先处理",
        InboxDelivery::Steer,
    )
    .await;
    assert!(enqueued.error.is_none());
    let before = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("消息");
    assert!(
        !user_messages(&before)
            .iter()
            .any(|content| content.contains("steer-msg")),
        "工具批次完成前不得插入 steer"
    );
    release.notify_one();
    wait_until(3_000, || async {
        let pending_zero = repositories
            .inbox
            .count_pending(&session_id)
            .await
            .map(|count| count == 0)
            .unwrap_or(false);
        pending_zero && provider.requests().len() == 2
    })
    .await;
    wait_until(3_000, || async {
        repositories
            .messages
            .list_messages(&session_id)
            .await
            .map(|messages| {
                messages
                    .last()
                    .is_some_and(|message| message.content.contains("已处理 steer"))
            })
            .unwrap_or(false)
    })
    .await;
    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    assert!(
        message_text(&requests[1].messages).contains("steer-msg 请优先处理"),
        "下一次模型请求必须包含 steer"
    );
    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("消息");
    assert_eq!(
        user_messages(&messages),
        vec!["父请求", "steer-msg 请优先处理"]
    );
}

#[tokio::test]
async fn send_now_cancels_active_turn_and_delivers_immediate_before_queue() {
    let root = temp_root("oc-inbox-send-now");
    let (repositories, session_id) = setup_session(&root).await;
    let release = Arc::new(Notify::new());
    let provider = Arc::new(RoutingProvider::new(vec![
        ("urgent", final_response("urgent done")),
        ("later", final_response("later done")),
    ]));
    provider.block_on("slow", Arc::clone(&release));
    let service = CoreService::with_provider(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "test",
        Arc::clone(&provider) as Arc<dyn oc_core::harness::ChatProvider>,
    )
    .expect("CoreService");
    let mut state = initialized_state(&service).await;
    let epoch = claim(&repositories, &session_id, "client-a").await;
    assert!(
        submit_turn(&service, &mut state, 1, &session_id, epoch, "slow")
            .await
            .error
            .is_none()
    );
    wait_until(2_000, || async { provider.requests().len() == 1 }).await;
    let queued = enqueue_rpc(
        &service,
        &mut state,
        2,
        &session_id,
        epoch,
        "later",
        InboxDelivery::Queue,
    )
    .await;
    assert!(queued.error.is_none());
    let sent = call_rpc(
        &service,
        &mut state,
        3,
        methods::SESSION_INBOX_SEND_NOW,
        serde_json::to_value(InboxSendNowParams {
            session_id: session_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            item_id: None,
            content: Some("urgent".to_owned()),
            attachments: Vec::new(),
            client_request_id: None,
        })
        .expect("参数"),
    )
    .await;
    assert!(sent.error.is_none(), "send_now 失败：{:?}", sent.error);
    let sent: oc_protocol::InboxSendNowResult =
        serde_json::from_value(sent.result.expect("结果")).expect("解析");
    assert!(sent.cancel_requested);
    wait_until(3_000, || async {
        repositories
            .inbox
            .count_pending(&session_id)
            .await
            .map(|count| count == 0)
            .unwrap_or(false)
            && provider.requests().len() == 3
    })
    .await;
    wait_until(3_000, || async {
        repositories
            .messages
            .list_messages(&session_id)
            .await
            .map(|messages| {
                messages
                    .iter()
                    .any(|message| message.content == "later done")
            })
            .unwrap_or(false)
    })
    .await;
    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("消息");
    assert_eq!(user_messages(&messages), vec!["slow", "urgent", "later"]);
    assert_eq!(provider.requests().len(), 3);
}

#[tokio::test]
async fn stop_pauses_pending_queue_until_resume() {
    let root = temp_root("oc-inbox-stop");
    let (repositories, session_id) = setup_session(&root).await;
    let release = Arc::new(Notify::new());
    let provider = Arc::new(RoutingProvider::new(vec![(
        "queued",
        final_response("queued done"),
    )]));
    provider.block_on("slow", Arc::clone(&release));
    let service = CoreService::with_provider(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "test",
        Arc::clone(&provider) as Arc<dyn oc_core::harness::ChatProvider>,
    )
    .expect("CoreService");
    let mut state = initialized_state(&service).await;
    let epoch = claim(&repositories, &session_id, "client-a").await;
    assert!(
        submit_turn(&service, &mut state, 1, &session_id, epoch, "slow")
            .await
            .error
            .is_none()
    );
    wait_until(2_000, || async { provider.requests().len() == 1 }).await;
    assert!(
        enqueue_rpc(
            &service,
            &mut state,
            2,
            &session_id,
            epoch,
            "queued",
            InboxDelivery::Queue,
        )
        .await
        .error
        .is_none()
    );
    let cancelled = call_rpc(
        &service,
        &mut state,
        3,
        methods::TURN_CANCEL,
        serde_json::to_value(TurnCancelParams {
            session_id: session_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
        })
        .expect("参数"),
    )
    .await;
    assert!(cancelled.error.is_none());
    wait_until(3_000, || async {
        repositories
            .inbox
            .inbox_state(&session_id)
            .await
            .map(|pause| pause.is_some_and(|pause| pause.reason == InboxPauseReason::UserStop))
            .unwrap_or(false)
    })
    .await;
    let listed: InboxListResult = serde_json::from_value(
        call_rpc(
            &service,
            &mut state,
            4,
            methods::SESSION_INBOX_LIST,
            serde_json::to_value(InboxListParams {
                session_id: session_id.clone(),
            })
            .expect("参数"),
        )
        .await
        .result
        .expect("结果"),
    )
    .expect("解析");
    assert_eq!(listed.items.len(), 1);
    assert_eq!(
        listed.paused.as_ref().map(|pause| pause.reason.as_str()),
        Some("user_stop")
    );
    let resumed = call_rpc(
        &service,
        &mut state,
        5,
        methods::SESSION_INBOX_RESUME,
        serde_json::to_value(InboxResumeParams {
            session_id: session_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
        })
        .expect("参数"),
    )
    .await;
    assert!(resumed.error.is_none());
    wait_until(3_000, || async {
        let pending_zero = repositories
            .inbox
            .count_pending(&session_id)
            .await
            .map(|count| count == 0)
            .unwrap_or(false);
        pending_zero && provider.requests().len() == 2
    })
    .await;
    assert_eq!(provider.requests().len(), 2);
}

#[tokio::test]
async fn pending_inbox_survives_restart_and_waits_for_controller_claim() {
    let root = temp_root("oc-inbox-restart");
    let (repositories, session_id) = setup_session(&root).await;
    repositories
        .inbox
        .enqueue(InboxEnqueue {
            session_id: session_id.clone(),
            content: "重放消息".to_owned(),
            attachments: Vec::new(),
            delivery: oc_core::domain::repositories::InboxDelivery::Queue,
            priority: InboxPriority::Normal,
            client_request_id: None,
            place_front: false,
            max_pending: None,
            now_ms: 1,
        })
        .await
        .expect("入队");
    drop(repositories);
    let database = SqliteDatabase::open(root.join("core.db"))
        .await
        .expect("重新打开数据库");
    let repositories = database.repositories();
    assert!(
        repositories
            .inbox
            .count_pending(&session_id)
            .await
            .expect("pending")
            == 1
    );
    let provider = Arc::new(MockProvider::new(vec![final_response("已恢复")]));
    let service = CoreService::with_provider(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "test",
        Arc::clone(&provider) as Arc<dyn oc_core::harness::ChatProvider>,
    )
    .expect("CoreService");
    assert!(
        provider.recorded_requests().is_empty(),
        "启动本身不得自动调用模型"
    );
    let mut state = initialized_state(&service).await;
    let response = call_rpc(
        &service,
        &mut state,
        1,
        methods::SESSION_CONTROLLER_CLAIM,
        serde_json::json!({"session_id": session_id, "client_id": "client-a"}),
    )
    .await;
    assert!(response.error.is_none());
    wait_until(3_000, || async {
        repositories
            .inbox
            .count_pending(&session_id)
            .await
            .map(|count| count == 0)
            .unwrap_or(false)
            && provider.recorded_requests().len() == 1
    })
    .await;
    assert_eq!(provider.recorded_requests().len(), 1);
}
