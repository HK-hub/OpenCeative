//! CoreClient 契约测试：真实 Core 二进制、类型化 RPC、事件流、controller 接管与启动器。

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use oc_client::{
    ClientEvent, ControllerStatus, CoreClient, CoreClientOptions, CoreLaunchOptions, EventStream,
};
use oc_protocol::{CreateSessionParams, EventKind, JsonRpcErrorCode, SessionUpdateParams, modes};

fn temp_root(prefix: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&root).expect("创建临时目录");
    root
}

fn endpoint_for(root: &std::path::Path) -> String {
    #[cfg(windows)]
    {
        let _ = root;
        format!(r"\\.\pipe\oc-contract-{}", uuid::Uuid::new_v4())
    }
    #[cfg(unix)]
    {
        let _ = root;
        // macOS sockaddr_un.sun_path 仅 104 字节，临时目录加 UUID 会超限；使用 /tmp 下的短路径。
        let id = uuid::Uuid::new_v4().simple().to_string();
        format!("/tmp/oc-contract-{}.sock", &id[..12])
    }
}

fn launch_options(root: &std::path::Path, endpoint: &str, token: &str) -> CoreLaunchOptions {
    CoreLaunchOptions {
        database: Some(root.join("core.db")),
        endpoint: Some(endpoint.to_owned()),
        core_binary: Some(PathBuf::from(env!("CARGO_BIN_EXE_opencreative-core"))),
        model: None,
        base_url: None,
        auth_token: Some(token.to_owned()),
        client_id: Some("client-a".to_owned()),
        startup_timeout_ms: 20_000,
    }
}

#[tokio::test]
async fn core_client_contract_launch_rpc_events_and_controller_takeover() {
    let root = temp_root("oc-client-contract");
    let project_dir = root.join("project");
    fs::create_dir_all(project_dir.join("src")).expect("项目目录");
    fs::write(project_dir.join("src/main.rs"), "fn main() {}").expect("写文件");
    let endpoint = endpoint_for(&root);
    let token = "contract-token";
    let options = launch_options(&root, &endpoint, token);

    let client = CoreClient::connect_or_launch(options.clone())
        .await
        .expect("启动并连接 Core");
    let health = client.health().await.expect("健康检查");
    assert!(health.database_ready);

    let project = client
        .add_project(&project_dir.to_string_lossy(), "contract")
        .await
        .expect("注册项目");
    let session = client
        .create_session(CreateSessionParams {
            project_id: project.id.clone(),
            title: "契约会话".to_owned(),
            mode: Some(modes::CODE.to_owned()),
            agent_profile: None,
            cwd: None,
            additional_dirs: Vec::new(),
            worktree: None,
        })
        .await
        .expect("创建会话");
    assert_eq!(session.project_id, project.id);

    let status = client
        .ensure_controller(&session.id)
        .await
        .expect("申请 controller");
    let ControllerStatus::Leased { lease_epoch } = status else {
        panic!("应获得 controller：{status:?}");
    };

    let mut stream = EventStream::new(client.clone(), session.id.clone(), 0);
    let updated = client
        .update_session(SessionUpdateParams {
            session_id: session.id.clone(),
            client_id: client.client_id().to_owned(),
            lease_epoch,
            title: Some("新标题".to_owned()),
            mode: Some(modes::WORK.to_owned()),
            agent_profile: None,
            clear_agent_profile: false,
            cwd: None,
            additional_dirs: None,
        })
        .await
        .expect("更新会话");
    assert_eq!(updated.title, "新标题");
    assert_eq!(updated.mode, modes::WORK);

    let mut saw_updated = false;
    for _ in 0..4 {
        let event = tokio::time::timeout(Duration::from_secs(10), stream.next())
            .await
            .expect("等待事件超时")
            .expect("事件流错误");
        if let ClientEvent::Persistent(event) = event
            && event.kind == EventKind::SessionUpdated
        {
            saw_updated = true;
            assert_eq!(event.payload["title"], serde_json::json!("新标题"));
            break;
        }
    }
    assert!(saw_updated, "应收到 SessionUpdated 持久事件");

    let files = client
        .search_files(&session.id, "main", Some(5))
        .await
        .expect("文件搜索");
    assert_eq!(files[0].path, "src/main.rs");
    assert!(
        client
            .list_messages(&session.id)
            .await
            .expect("消息列表")
            .is_empty()
    );

    let other = CoreClient::connect(CoreClientOptions::new(endpoint.clone(), token, "client-b"))
        .await
        .expect("第二客户端连接既有 Core");
    let conflict = other
        .ensure_controller(&session.id)
        .await
        .expect("检查 controller 冲突");
    let ControllerStatus::Conflict { controller } = conflict else {
        panic!("应检测到 controller 冲突：{conflict:?}");
    };
    assert_eq!(controller.client_id, "client-a");
    let takeover = other
        .takeover_controller(&session.id, &controller)
        .await
        .expect("接管 controller");
    assert!(takeover.applied);
    assert_eq!(
        takeover
            .controller
            .as_ref()
            .map(|current| current.client_id.as_str()),
        Some("client-b")
    );

    let stale = client
        .update_session(SessionUpdateParams {
            session_id: session.id.clone(),
            client_id: client.client_id().to_owned(),
            lease_epoch,
            title: Some("越权".to_owned()),
            mode: None,
            agent_profile: None,
            clear_agent_profile: false,
            cwd: None,
            additional_dirs: None,
        })
        .await;
    assert!(matches!(
        stale,
        Err(oc_client::ClientError::Rpc(error))
            if error.code == JsonRpcErrorCode::UNAUTHORIZED
    ));

    other.shutdown().await.expect("关闭第二客户端");
    client.shutdown().await.expect("关闭 Core");
    assert!(
        CoreClient::connect(CoreClientOptions::new(endpoint, token, "client-c"))
            .await
            .is_err(),
        "关闭后端点不应再可连接"
    );
}
