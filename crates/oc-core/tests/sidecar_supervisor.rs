//! Sidecar 监督器测试：握手、请求关联、远程错误、自动重启与优雅关闭。

use std::collections::BTreeMap;

use oc_core::harness::sidecar::{
    ProcessSidecarSupervisor, SidecarConfig, SidecarError, SidecarState, SidecarSupervisor,
};
use serde_json::json;

fn echo_config() -> SidecarConfig {
    let mut config = SidecarConfig::new("echo", env!("CARGO_BIN_EXE_oc-sidecar-echo"));
    config.env = BTreeMap::new();
    config
}

#[test]
fn sidecar_config_rejects_invalid_timeouts() {
    let mut config = echo_config();
    config.handshake_timeout_ms = 0;
    assert!(ProcessSidecarSupervisor::new(config).is_err());
    let mut config = echo_config();
    config.request_timeout_ms = 0;
    assert!(ProcessSidecarSupervisor::new(config).is_err());
    assert!(SidecarConfig::new("", "echo").validate().is_err());
    assert!(SidecarConfig::new("echo", " ").validate().is_err());
}

#[tokio::test]
async fn sidecar_handshakes_handles_requests_and_shuts_down() {
    let supervisor = ProcessSidecarSupervisor::new(echo_config()).expect("创建监督器");
    let status = supervisor.start().await.expect("启动");
    assert_eq!(status.state, SidecarState::Running);
    assert!(status.pid.is_some());
    let pong = supervisor.request("ping", json!({})).await.expect("ping");
    assert_eq!(pong["pong"], json!(true));
    let echoed = supervisor
        .request("echo", json!({"message": "你好"}))
        .await
        .expect("echo");
    assert_eq!(echoed["echo"]["message"], json!("你好"));
    let error = supervisor
        .request("missing", json!({}))
        .await
        .expect_err("未知方法应返回远程错误");
    assert!(matches!(error, SidecarError::Remote { code: -32601, .. }));
    supervisor.shutdown().await.expect("关闭");
    assert_eq!(supervisor.status().state, SidecarState::Stopped);
    let after = supervisor
        .request("ping", json!({}))
        .await
        .expect_err("关闭后禁止请求");
    assert!(matches!(after, SidecarError::ShutDown));
}

#[tokio::test]
async fn sidecar_restarts_after_crash_within_limit() {
    let mut config = echo_config();
    config.restart_backoff_ms = 10;
    config.max_restarts = 2;
    let supervisor = ProcessSidecarSupervisor::new(config).expect("创建监督器");
    supervisor.start().await.expect("启动");
    let _ = supervisor.request("crash", json!({})).await;
    let pong = supervisor
        .request("ping", json!({}))
        .await
        .expect("崩溃后自动重启");
    assert_eq!(pong["pong"], json!(true));
    let status = supervisor.status();
    assert_eq!(status.state, SidecarState::Running);
    assert_eq!(status.restarts, 1);
    supervisor.shutdown().await.expect("关闭");
}
