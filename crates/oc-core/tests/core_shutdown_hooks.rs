//! Core 关闭生命周期测试：活跃会话退出时通过命令 Hook 触发 SessionEnd。

mod common;

use std::fs;
use std::path::Path;
use std::sync::Arc;

use common::harness_support::final_response;
use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::CoreService;
use oc_core::harness::{
    ChatProvider, HarnessSettings, HookCommandConfig, HooksSettings, MockProvider,
};
use oc_protocol::{RequestId, RpcRequest, TurnStartParams, methods};

const SESSION_END_ID: &str = "session-end-marker";
const MARKER_CONTENT: &str = "session-ended";

fn write_marker_command(path: &Path) -> Vec<String> {
    let path = path.to_string_lossy();
    #[cfg(windows)]
    {
        let escaped = path.replace('\'', "''");
        vec![
            "powershell".to_owned(),
            "-NoProfile".to_owned(),
            "-NonInteractive".to_owned(),
            "-Command".to_owned(),
            format!("Set-Content -LiteralPath '{escaped}' -Value '{MARKER_CONTENT}'"),
        ]
    }
    #[cfg(not(windows))]
    {
        let escaped = path.replace('\'', "'\\''");
        vec![
            "sh".to_owned(),
            "-c".to_owned(),
            format!("printf '%s' '{MARKER_CONTENT}' > '{escaped}'"),
        ]
    }
}

#[tokio::test]
async fn core_shutdown_hooks_emits_session_end_for_active_sessions() {
    let root = temp_root("oc-shutdown-hooks");
    let (repositories, session_id) = setup_session(&root).await;
    let marker = root.join("session-end.marker");
    let claim = repositories
        .controllers
        .claim_controller(&session_id, "client-a")
        .await
        .expect("申请 controller");
    let lease_epoch = claim.controller.expect("controller 租约").lease_epoch;
    let settings = HarnessSettings {
        hooks: HooksSettings {
            commands: vec![HookCommandConfig {
                id: SESSION_END_ID.to_owned(),
                enabled: true,
                events: vec!["SessionEnd".to_owned()],
                command: write_marker_command(&marker),
                timeout_ms: 5_000,
                ..HookCommandConfig::default()
            }],
            ..HooksSettings::default()
        },
        ..HarnessSettings::default()
    };
    let provider = Arc::new(MockProvider::new(vec![final_response("完成")]));
    let service = CoreService::with_provider_and_settings(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "test",
        provider as Arc<dyn ChatProvider>,
        settings,
    )
    .expect("创建 CoreService");
    let mut state = initialized_state(&service).await;
    let response = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(2),
                methods::TURN_START,
                &TurnStartParams {
                    attachments: Vec::new(),
                    session_id: session_id.clone(),
                    client_id: "client-a".to_owned(),
                    lease_epoch,
                    prompt: "触发活跃会话".to_owned(),
                },
            )
            .expect("构造 turn.start"),
        )
        .await;
    assert!(response.error.is_none(), "turn 应完成：{response:?}");
    assert!(!marker.exists(), "普通 turn 结束不得触发 SessionEnd");

    service.shutdown_hooks().await;
    assert_eq!(
        fs::read_to_string(&marker)
            .expect("读取 SessionEnd 标记")
            .trim(),
        MARKER_CONTENT
    );
    service.shutdown_hooks().await;
    assert_eq!(
        fs::read_to_string(&marker).expect("再次读取标记").trim(),
        MARKER_CONTENT
    );
}
