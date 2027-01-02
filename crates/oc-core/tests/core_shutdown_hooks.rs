//! Core 关闭生命周期测试：活跃会话退出时通过命令 Hook 触发 SessionEnd。

mod common;

use std::collections::BTreeMap;
use std::fs;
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
/// 通过 Hook 命令 `env` 注入给子进程的标记路径变量名。
const MARKER_ENV: &str = "OC_TEST_SESSION_END_MARKER";
/// 由 Hook 子进程精确调用的辅助测试名。
const MARKER_WRITER_TEST: &str = "session_end_marker_writer";

/// 由 Hook 子进程以 `--exact session_end_marker_writer --ignored` 调用：
/// 把标记写入环境变量指定的路径。普通测试运行不会执行（`#[ignore]`），
/// 从而避免依赖 PowerShell/sh 等外部 shell 在 CI 上的启动耗时与转义差异。
#[test]
#[ignore = "仅供 SessionEnd Hook 子进程调用"]
fn session_end_marker_writer() {
    let path = std::env::var(MARKER_ENV).expect("缺少标记路径环境变量");
    fs::write(path, MARKER_CONTENT).expect("写入 SessionEnd 标记");
}

/// 构造 Hook 命令：直接执行当前测试二进制并精确运行辅助测试，避免外部 shell。
fn marker_hook_command() -> Vec<String> {
    let exe = std::env::current_exe().expect("定位当前测试二进制");
    vec![
        exe.to_string_lossy().into_owned(),
        "--exact".to_owned(),
        MARKER_WRITER_TEST.to_owned(),
        "--ignored".to_owned(),
    ]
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
                command: marker_hook_command(),
                env: BTreeMap::from([(
                    MARKER_ENV.to_owned(),
                    marker.to_string_lossy().into_owned(),
                )]),
                timeout_ms: 15_000,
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
