//! 验证本地 IPC 传输上的握手、会话生命周期、controller 租约与事件游标。

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
#[cfg(windows)]
use std::time::{SystemTime, UNIX_EPOCH};

use oc_client::LocalClient;
use oc_core::{CoreService, SqliteDatabase, serve};
use oc_protocol::{
    ControllerClaimParams, CreateSessionParams, HealthResult, ListEventsParams, Project,
    ProjectAddParams, SessionCreateResult, methods,
};

fn temp_root() -> PathBuf {
    let root = std::env::temp_dir().join(format!("opencreative-ipc-test-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&root).expect("temp root");
    root
}

fn unique_endpoint(root: &std::path::Path) -> String {
    #[cfg(windows)]
    {
        let _ = root;
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        format!(r"\\.\pipe\opencreative-test-{}-{nonce}", std::process::id())
    }
    #[cfg(unix)]
    {
        let _ = root;
        // macOS 的 sockaddr_un.sun_path 上限为 104 字节，临时目录内长路径会绑定失败。
        let id = uuid::Uuid::new_v4().simple().to_string();
        format!("/tmp/oc-ipc-{}.sock", &id[..12])
    }
}

async fn connect_with_retry(endpoint: &str) -> LocalClient {
    for _ in 0..100 {
        match LocalClient::connect(endpoint).await {
            Ok(client) => return client,
            Err(_) => tokio::time::sleep(Duration::from_millis(20)).await,
        }
    }
    panic!("无法在超时时间内连接到本地 IPC 端点");
}

#[tokio::test]
async fn client_runs_session_lifecycle_over_local_ipc() {
    let root = temp_root();
    let project_path = root.join("project");
    fs::create_dir_all(&project_path).expect("project dir");

    let database = SqliteDatabase::open(root.join("core.db"))
        .await
        .expect("database opens");
    let repositories = database.repositories();
    let service = Arc::new(
        CoreService::new(repositories, "ipc-token".to_owned(), "0.1.0".to_owned())
            .expect("valid core config"),
    );
    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    let endpoint = unique_endpoint(&root);
    let server = tokio::spawn(serve(endpoint.clone(), service, shutdown_rx));

    let client = connect_with_retry(&endpoint).await;
    let initialized = client
        .initialize("ipc-test-client", "0.1.0", "ipc-token")
        .await
        .expect("handshake succeeds");
    assert_eq!(initialized.protocol_version, oc_protocol::PROTOCOL_VERSION);

    let health: HealthResult = client
        .call(methods::RUNTIME_HEALTH, &serde_json::json!({}))
        .await
        .expect("health succeeds");
    assert_eq!(health.session_count, 0);

    let project: Project = client
        .call(
            methods::PROJECT_ADD,
            &ProjectAddParams {
                path: project_path.to_string_lossy().into_owned(),
                name: "ipc-project".to_owned(),
            },
        )
        .await
        .expect("project add succeeds");

    let created: SessionCreateResult = client
        .call(
            methods::SESSION_CREATE,
            &CreateSessionParams {
                project_id: project.id,
                title: "ipc-session".to_owned(),
                mode: None,
                agent_profile: None,
                cwd: None,
                additional_dirs: Vec::new(),
                worktree: None,
            },
        )
        .await
        .expect("session create succeeds");

    let claim_value: serde_json::Value = client
        .call(
            methods::SESSION_CONTROLLER_CLAIM,
            &ControllerClaimParams {
                session_id: created.session.id.clone(),
                client_id: "ipc-test-client".to_owned(),
            },
        )
        .await
        .expect("controller claim succeeds");
    let claim: oc_protocol::ControllerClaimResult =
        serde_json::from_value(claim_value).expect("claim result json");
    assert!(claim.leased);

    let events: oc_protocol::ListEventsResult = serde_json::from_value(
        client
            .call(
                methods::EVENT_LIST,
                &ListEventsParams {
                    session_id: created.session.id,
                    after_seq: 0,
                    limit: Some(10),
                },
            )
            .await
            .expect("events succeed"),
    )
    .expect("events json");
    assert_eq!(events.events.len(), 2);
    assert_eq!(events.next_after_seq, 2);
    assert_eq!(
        events.events[0].kind,
        oc_protocol::EventKind::SessionCreated
    );
    assert_eq!(
        events.events[1].kind,
        oc_protocol::EventKind::ControllerClaimed
    );

    shutdown_tx.send(true).expect("shutdown signal");
    tokio::time::timeout(Duration::from_secs(3), server)
        .await
        .expect("server stops before timeout")
        .expect("server task joins")
        .expect("server returns ok");
}
