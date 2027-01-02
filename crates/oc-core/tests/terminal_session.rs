//! 持久终端会话测试：进程内多会话、游标缓冲、RPC 与守护进程跨客户端重附着。

mod common;

use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::CoreService;
use oc_core::harness::terminal_session::{
    DaemonTerminalSessionSupervisor, InProcessTerminalSessionSupervisor, OutputRing,
    TerminalDaemon, TerminalSessionInfo, TerminalSessionStatus, TerminalSessionSupervisor,
    TerminalSpawnRequest,
};
use oc_core::harness::{HarnessSettings, SystemClock, UuidIdGenerator};
use oc_protocol::{
    RequestId, RpcRequest, TerminalListParams, TerminalListResult, TerminalReadResult,
    TerminalRemoveResult, TerminalSpawnResult, methods,
};
use serde_json::json;
use tokio::sync::watch;

const WAIT_TIMEOUT: Duration = Duration::from_secs(20);

fn echo_program(marker: &str) -> (String, Vec<String>) {
    #[cfg(windows)]
    {
        (
            "cmd.exe".to_owned(),
            vec!["/C".to_owned(), format!("echo {marker}")],
        )
    }
    #[cfg(unix)]
    {
        (
            "sh".to_owned(),
            vec!["-c".to_owned(), format!("printf {marker}")],
        )
    }
}

fn shell_program() -> String {
    #[cfg(windows)]
    {
        "cmd.exe".to_owned()
    }
    #[cfg(unix)]
    {
        "/bin/sh".to_owned()
    }
}

fn eol() -> &'static str {
    if cfg!(windows) { "\r\n" } else { "\n" }
}

fn supervisor() -> InProcessTerminalSessionSupervisor {
    InProcessTerminalSessionSupervisor::new(
        Arc::new(HarnessSettings::default()),
        Arc::new(SystemClock),
        Arc::new(UuidIdGenerator),
    )
}

async fn read_until(
    supervisor: &dyn TerminalSessionSupervisor,
    terminal_id: &str,
    needle: &str,
) -> String {
    let deadline = tokio::time::Instant::now() + WAIT_TIMEOUT;
    let mut cursor = 0_u64;
    let mut collected = Vec::new();
    loop {
        let chunk = supervisor
            .read(terminal_id, Some(cursor), 64 * 1024)
            .await
            .expect("读取终端输出");
        cursor = chunk.next_cursor;
        collected.extend_from_slice(&chunk.data);
        let text = String::from_utf8_lossy(&collected).into_owned();
        if text.contains(needle) {
            return text;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "等待输出 {needle:?} 超时，当前输出：{text:?}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[test]
fn output_ring_tracks_absolute_cursor_and_truncation() {
    let mut ring = OutputRing::new(4096);
    ring.push(b"abc");
    let (data, next, total, truncated) = ring.read_after(0, 16);
    assert_eq!(data, b"abc");
    assert_eq!(next, 3);
    assert_eq!(total, 3);
    assert!(!truncated);
    let overflow = vec![b'x'; 5000];
    ring.push(&overflow);
    assert!(ring.truncated());
    let (_, _, total, _) = ring.read_after(3, 16);
    assert_eq!(total, 5003);
    let (data, next, _, truncated) = ring.read_after(0, 16);
    assert!(truncated, "游标早于缓冲起点必须标记截断");
    assert_eq!(data.len(), 16);
    assert_eq!(next, (5003 - 4096) + 16, "缓冲起点 = 5003 - 4096");
}

#[tokio::test]
async fn in_process_runs_background_pty_and_keeps_scrollback() {
    let supervisor = supervisor();
    let (program, args) = echo_program("OC_TERM_ECHO_OK");
    let info = supervisor
        .spawn(TerminalSpawnRequest {
            session_id: Some("session-1".to_owned()),
            name: Some("echo".to_owned()),
            program: Some(program),
            args,
            cwd: Some(std::env::temp_dir()),
            cols: Some(100),
            rows: Some(30),
        })
        .await
        .expect("启动会话");
    assert_eq!(info.session_id.as_deref(), Some("session-1"));
    let text = read_until(&supervisor, &info.id, "OC_TERM_ECHO_OK").await;
    assert!(text.contains("OC_TERM_ECHO_OK"));
    let listed = supervisor.list(Some("session-1")).await.expect("列出会话");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, info.id);
    assert!(supervisor.remove(&info.id).await.expect("移除"));
    assert!(supervisor.list(None).await.expect("空列表").is_empty());
}

#[tokio::test]
async fn in_process_supports_interactive_io_resize_and_terminate() {
    let supervisor = supervisor();
    let info = supervisor
        .spawn(TerminalSpawnRequest {
            session_id: None,
            name: None,
            program: Some(shell_program()),
            args: Vec::new(),
            cwd: Some(std::env::temp_dir()),
            cols: None,
            rows: None,
        })
        .await
        .expect("启动 shell");
    let marker = "OC_TERM_INTERACTIVE";
    let command = format!("echo {marker}{}", eol());
    supervisor
        .write(&info.id, command.into_bytes())
        .await
        .expect("写入命令");
    let text = read_until(&supervisor, &info.id, marker).await;
    assert!(text.contains(marker));
    let resized = supervisor.resize(&info.id, 120, 40).await.expect("缩放");
    assert_eq!((resized.cols, resized.rows), (120, 40));
    assert!(supervisor.terminate(&info.id).await.expect("终止"));
    let listed = supervisor.list(None).await.expect("列出");
    assert_eq!(listed[0].status, TerminalSessionStatus::Terminated);
    supervisor.remove(&info.id).await.expect("移除");
}

#[tokio::test]
async fn in_process_enforces_session_limit() {
    let supervisor = supervisor();
    let mut ids = Vec::new();
    for index in 0..16 {
        let (program, args) = echo_program(&format!("OC_TERM_LIMIT_{index}"));
        let info = supervisor
            .spawn(TerminalSpawnRequest {
                session_id: None,
                name: None,
                program: Some(program),
                args,
                cwd: Some(std::env::temp_dir()),
                cols: None,
                rows: None,
            })
            .await
            .expect("启动会话");
        ids.push(info.id);
    }
    let (program, args) = echo_program("OC_TERM_LIMIT_OVERFLOW");
    let overflow = supervisor
        .spawn(TerminalSpawnRequest {
            session_id: None,
            name: None,
            program: Some(program),
            args,
            cwd: Some(std::env::temp_dir()),
            cols: None,
            rows: None,
        })
        .await;
    assert!(matches!(
        overflow,
        Err(oc_core::harness::terminal_session::TerminalSessionError::TooManySessions(_))
    ));
    for id in ids {
        let _ = supervisor.remove(&id).await;
    }
}

async fn call(
    service: &CoreService,
    state: &mut oc_core::ConnectionState,
    id: i64,
    method: &str,
    params: serde_json::Value,
) -> oc_protocol::RpcResponse {
    service
        .handle(
            state,
            RpcRequest::from_params(RequestId::Integer(id), method, &params).expect("构造请求"),
        )
        .await
}

fn result<T: serde::de::DeserializeOwned>(response: oc_protocol::RpcResponse) -> T {
    assert!(response.error.is_none(), "RPC 应成功：{:?}", response.error);
    serde_json::from_value(response.result.expect("结果")).expect("解析结果")
}

#[tokio::test]
async fn terminal_rpc_spawns_reads_lists_and_removes() {
    let root = temp_root("oc-terminal-rpc");
    let (repositories, session_id) = setup_session(&root).await;
    let service = CoreService::new(repositories, TEST_AUTH_TOKEN, "test").expect("服务");
    let mut state = initialized_state(&service).await;
    let (program, args) = echo_program("OC_TERM_RPC_OK");
    let spawn: TerminalSpawnResult = result(
        call(
            &service,
            &mut state,
            10,
            methods::TERMINAL_SPAWN,
            json!({
                "session_id": session_id,
                "program": program,
                "args": args,
                "cwd": root.join("project").to_string_lossy(),
                "cols": 90,
                "rows": 25
            }),
        )
        .await,
    );
    assert_eq!(
        spawn.session.session_id.as_deref(),
        Some(session_id.as_str())
    );

    let deadline = tokio::time::Instant::now() + WAIT_TIMEOUT;
    let mut cursor = 0_u64;
    let mut collected = Vec::new();
    loop {
        let read: TerminalReadResult = result(
            call(
                &service,
                &mut state,
                11,
                methods::TERMINAL_READ,
                json!({
                    "terminal_id": spawn.session.id,
                    "after_cursor": cursor,
                    "max_bytes": 65536
                }),
            )
            .await,
        );
        cursor = read.next_cursor;
        collected.extend_from_slice(&BASE64.decode(&read.data_base64).expect("base64"));
        if String::from_utf8_lossy(&collected).contains("OC_TERM_RPC_OK") {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "RPC 读取超时");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let list: TerminalListResult = result(
        call(
            &service,
            &mut state,
            12,
            methods::TERMINAL_LIST,
            serde_json::to_value(TerminalListParams {
                session_id: Some(session_id.clone()),
            })
            .expect("参数"),
        )
        .await,
    );
    assert_eq!(list.sessions.len(), 1);
    let removed: TerminalRemoveResult = result(
        call(
            &service,
            &mut state,
            13,
            methods::TERMINAL_REMOVE,
            json!({ "terminal_id": spawn.session.id }),
        )
        .await,
    );
    assert!(removed.removed);
}

fn daemon_endpoint(root: &std::path::Path) -> String {
    #[cfg(windows)]
    {
        let _ = root;
        format!(r"\\.\pipe\oc-term-test-{}", uuid::Uuid::new_v4())
    }
    #[cfg(unix)]
    {
        let _ = root;
        // macOS 的 sockaddr_un.sun_path 上限为 104 字节，使用 /tmp 下的短路径避免超限。
        let id = uuid::Uuid::new_v4().simple().to_string();
        format!("/tmp/oc-term-{}.sock", &id[..12])
    }
}

async fn connect_with_retry(endpoint: &str) -> DaemonTerminalSessionSupervisor {
    let deadline = tokio::time::Instant::now() + WAIT_TIMEOUT;
    loop {
        match DaemonTerminalSessionSupervisor::connect(endpoint).await {
            Ok(client) => return client,
            Err(error) => {
                assert!(
                    tokio::time::Instant::now() < deadline,
                    "连接守护进程超时：{error}"
                );
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
    }
}

#[tokio::test]
async fn daemon_reattaches_surviving_sessions_after_client_restart() {
    let root = temp_root("oc-terminal-daemon");
    let endpoint = daemon_endpoint(&root);
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let server_endpoint = endpoint.clone();
    let server = tokio::spawn(async move {
        TerminalDaemon::with_defaults()
            .serve(server_endpoint, shutdown_rx)
            .await
    });
    let first = connect_with_retry(&endpoint).await;
    let (program, args) = echo_program("OC_TERM_DAEMON_OK");
    let info = first
        .spawn(TerminalSpawnRequest {
            session_id: Some("daemon-session".to_owned()),
            name: None,
            program: Some(program),
            args,
            cwd: Some(root.clone()),
            cols: None,
            rows: None,
        })
        .await
        .expect("守护进程启动会话");
    let _ = read_until(&first, &info.id, "OC_TERM_DAEMON_OK").await;
    drop(first);

    let second = connect_with_retry(&endpoint).await;
    let listed: Vec<TerminalSessionInfo> = second.list(None).await.expect("重连后列出会话");
    assert!(
        listed.iter().any(|session| session.id == info.id),
        "Core 重启后应能重新附着仍存活的终端会话"
    );
    let output = read_until(&second, &info.id, "OC_TERM_DAEMON_OK").await;
    assert!(output.contains("OC_TERM_DAEMON_OK"));
    assert!(second.remove(&info.id).await.expect("移除"));
    let _ = shutdown_tx.send(true);
    match tokio::time::timeout(Duration::from_secs(5), server).await {
        Ok(Ok(Ok(()))) => {}
        Ok(other) => panic!("守护进程退出异常：{other:?}"),
        Err(_) => panic!("守护进程关闭超时"),
    }
}
