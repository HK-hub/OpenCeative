//! WP-4 集成测试：单 IPC 连接完成异步 turn、事件订阅、同连接审批与取消。

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
#[cfg(windows)]
use std::time::{SystemTime, UNIX_EPOCH};

use common::harness_support::{final_response, tool_response};
use oc_client::LocalClient;
use oc_core::harness::{ChatProvider, MockProvider};
use oc_core::{CoreService, SqliteDatabase, serve};
use oc_protocol::{
    ApprovalDecision, ApprovalRespondParams, ControllerClaimParams, CreateSessionParams, Event,
    EventKind, EventNotification, Project, ProjectAddParams, RpcNotification, SessionCreateResult,
    TurnCancelParams, TurnCancelResult, TurnStartParams, TurnSubmitResult, methods, tools,
};
use tokio::sync::broadcast;

const AUTH_TOKEN: &str = "stream-token";
const CLIENT_ID: &str = "stream-client";
const EVENT_TIMEOUT: Duration = Duration::from_secs(5);

fn temp_endpoint() -> (PathBuf, String) {
    let root = std::env::temp_dir().join(format!("oc-stream-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&root).expect("创建测试目录");
    #[cfg(windows)]
    let endpoint = {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("系统时间有效")
            .as_nanos();
        format!(r"\\.\pipe\oc-stream-{}-{nonce}", std::process::id())
    };
    #[cfg(unix)]
    let endpoint = {
        // macOS 的 sockaddr_un.sun_path 上限为 104 字节，使用 /tmp 下的短路径避免超限。
        let id = uuid::Uuid::new_v4().simple().to_string();
        format!("/tmp/oc-stream-{}.sock", &id[..12])
    };
    (root, endpoint)
}

async fn connect(endpoint: &str) -> LocalClient {
    for _ in 0..100 {
        if let Ok(client) = LocalClient::connect(endpoint).await {
            client
                .initialize(CLIENT_ID, "0.1.0", AUTH_TOKEN)
                .await
                .expect("初始化握手");
            return client;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("无法连接到 IPC 端点");
}

async fn create_claimed_session(client: &LocalClient, root: &Path) -> (String, u64) {
    let project_dir = root.join("project");
    fs::create_dir_all(&project_dir).expect("创建项目目录");
    let project: Project = client
        .call(
            methods::PROJECT_ADD,
            &ProjectAddParams {
                path: project_dir.to_string_lossy().into_owned(),
                name: "stream-project".to_owned(),
            },
        )
        .await
        .expect("注册项目");
    let created: SessionCreateResult = client
        .call(
            methods::SESSION_CREATE,
            &CreateSessionParams {
                project_id: project.id,
                title: "stream-session".to_owned(),
                mode: None,
                agent_profile: None,
                cwd: None,
                additional_dirs: Vec::new(),
                worktree: None,
            },
        )
        .await
        .expect("创建会话");
    let session_id = created.session.id;
    let claim: oc_protocol::ControllerClaimResult = client
        .call(
            methods::SESSION_CONTROLLER_CLAIM,
            &ControllerClaimParams {
                session_id: session_id.clone(),
                client_id: CLIENT_ID.to_owned(),
            },
        )
        .await
        .expect("申请 controller");
    let lease_epoch = claim.controller.expect("controller 租约").lease_epoch;
    (session_id, lease_epoch)
}

async fn next_event(
    receiver: &mut broadcast::Receiver<RpcNotification>,
    predicate: impl Fn(&Event) -> bool,
) -> Event {
    let deadline = tokio::time::Instant::now() + EVENT_TIMEOUT;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        let notification = tokio::time::timeout(remaining, receiver.recv())
            .await
            .expect("等待事件超时")
            .expect("通知通道未关闭");
        if notification.method != methods::EVENT_NOTIFICATION {
            continue;
        }
        let params = notification.params.expect("事件通知载荷");
        let payload: EventNotification = serde_json::from_value(params).expect("解析事件通知");
        if predicate(&payload.event) {
            return payload.event;
        }
    }
}

#[tokio::test]
async fn single_connection_streams_turn_and_answers_approval() {
    let (root, endpoint) = temp_endpoint();
    let database = SqliteDatabase::open(root.join("core.db"))
        .await
        .expect("打开数据库");
    let provider: Arc<dyn ChatProvider> = Arc::new(MockProvider::new(vec![
        tool_response(
            "call-write",
            tools::WRITE_FILE,
            r#"{"path":"approved.txt","content":"ok"}"#,
        ),
        final_response("写入完成"),
    ]));
    let service = Arc::new(
        CoreService::with_provider(
            database.repositories(),
            AUTH_TOKEN.to_owned(),
            "0.1.0".to_owned(),
            provider,
        )
        .expect("装配 Core"),
    );
    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    let server = tokio::spawn(serve(endpoint.clone(), service, shutdown_rx));

    let client = connect(&endpoint).await;
    let (session_id, lease_epoch) = create_claimed_session(&client, &root).await;
    let mut events = client
        .subscribe_events(&session_id, 0)
        .await
        .expect("订阅事件");
    let handle: TurnSubmitResult = client
        .call(
            methods::TURN_SUBMIT,
            &TurnStartParams {
                attachments: Vec::new(),
                session_id: session_id.clone(),
                client_id: CLIENT_ID.to_owned(),
                lease_epoch,
                prompt: "写文件".to_owned(),
            },
        )
        .await
        .expect("异步提交 turn");
    assert!(!handle.run_id.is_empty());

    let approval_event = next_event(&mut events, |event| {
        event.kind == EventKind::ApprovalRequested
    })
    .await;
    let approval_id = approval_event
        .payload
        .get("approval_id")
        .and_then(serde_json::Value::as_str)
        .expect("审批事件携带 id")
        .to_owned();
    let resolved: oc_protocol::ApprovalRespondResult = client
        .call(
            methods::APPROVAL_RESPOND,
            &ApprovalRespondParams {
                session_id: session_id.clone(),
                approval_id,
                client_id: CLIENT_ID.to_owned(),
                lease_epoch,
                decision: ApprovalDecision::Allow,
            },
        )
        .await
        .expect("同连接响应审批");
    assert!(resolved.resolved);

    let completed = next_event(&mut events, |event| event.kind == EventKind::TurnCompleted).await;
    assert_eq!(completed.payload["content"], "写入完成");
    assert_eq!(
        fs::read_to_string(root.join("project").join("approved.txt")).expect("读取写入文件"),
        "ok"
    );

    shutdown_tx.send(true).expect("发送关闭信号");
    let _ = tokio::time::timeout(Duration::from_secs(3), server).await;
}

#[tokio::test]
async fn single_connection_cancels_submitted_turn() {
    let (root, endpoint) = temp_endpoint();
    let database = SqliteDatabase::open(root.join("core.db"))
        .await
        .expect("打开数据库");
    let (arrived_tx, mut arrived_rx) = tokio::sync::watch::channel(false);
    let service = Arc::new(
        CoreService::with_provider(
            database.repositories(),
            AUTH_TOKEN.to_owned(),
            "0.1.0".to_owned(),
            Arc::new(HangingProvider {
                arrived: arrived_tx,
            }),
        )
        .expect("装配 Core"),
    );
    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    let server = tokio::spawn(serve(endpoint.clone(), service, shutdown_rx));
    let client = connect(&endpoint).await;
    let (session_id, lease_epoch) = create_claimed_session(&client, &root).await;
    let mut events = client
        .subscribe_events(&session_id, 0)
        .await
        .expect("订阅事件");
    let _: TurnSubmitResult = client
        .call(
            methods::TURN_SUBMIT,
            &TurnStartParams {
                attachments: Vec::new(),
                session_id: session_id.clone(),
                client_id: CLIENT_ID.to_owned(),
                lease_epoch,
                prompt: "挂起".to_owned(),
            },
        )
        .await
        .expect("提交挂起 turn");
    tokio::time::timeout(EVENT_TIMEOUT, arrived_rx.wait_for(|arrived| *arrived))
        .await
        .expect("等待 Provider 到达超时")
        .expect("通知通道有效");
    let cancel: TurnCancelResult = client
        .call(
            methods::TURN_CANCEL,
            &TurnCancelParams {
                session_id: session_id.clone(),
                client_id: CLIENT_ID.to_owned(),
                lease_epoch,
            },
        )
        .await
        .expect("同连接取消 turn");
    assert!(cancel.cancel_requested);
    let cancelled = next_event(&mut events, |event| event.kind == EventKind::TurnCancelled).await;
    assert_eq!(cancelled.session_id, session_id);

    shutdown_tx.send(true).expect("发送关闭信号");
    let _ = tokio::time::timeout(Duration::from_secs(3), server).await;
}

struct HangingProvider {
    arrived: tokio::sync::watch::Sender<bool>,
}

impl ChatProvider for HangingProvider {
    fn stream(
        &self,
        _request: oc_core::harness::ChatRequest,
        cancel: oc_core::harness::CancelToken,
    ) -> oc_core::harness::ProviderFuture<
        '_,
        Result<oc_core::harness::ProviderStream, oc_core::harness::ProviderError>,
    > {
        Box::pin(async move {
            let _ = self.arrived.send(true);
            let mut cancel = cancel;
            if !*cancel.borrow() {
                let _ = cancel.wait_for(|value| *value).await;
            }
            Err(oc_core::harness::ProviderError::Cancelled)
        })
    }
}
