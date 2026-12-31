//! 提示词输入 RPC 端到端测试：turn.start 统一解析与错误映射。

mod common;

use std::fs;
use std::sync::Arc;

use common::goal_support::call_rpc;
use common::harness_support::final_response;
use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::CoreService;
use oc_core::harness::{ChatProvider, ChatRole, MockProvider};
use oc_protocol::{JsonRpcErrorCode, TurnStartParams, TurnStartResult, methods};

#[tokio::test]
async fn turn_start_resolves_file_mentions_and_maps_prompt_errors() {
    let root = temp_root("oc-prompt-rpc");
    let (repositories, session_id) = setup_session(&root).await;
    fs::write(root.join("project").join("notes.txt"), "rpc-file-body").expect("写文本");
    let claim = repositories
        .controllers
        .claim_controller(&session_id, "client-a")
        .await
        .expect("申请 controller");
    let lease_epoch = claim.controller.expect("租约").lease_epoch;
    let provider = Arc::new(MockProvider::new(vec![final_response("完成")]));
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let service = CoreService::with_provider(
        repositories.clone(),
        TEST_AUTH_TOKEN.to_owned(),
        "0.1.0".to_owned(),
        provider_dyn,
    )
    .expect("CoreService");
    let mut state = initialized_state(&service).await;

    let success = call_rpc(
        &service,
        &mut state,
        2,
        methods::TURN_START,
        serde_json::to_value(TurnStartParams {
            session_id: session_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch,
            prompt: "请阅读 @notes.txt".to_owned(),
            attachments: Vec::new(),
        })
        .expect("参数"),
    )
    .await;
    assert!(
        success.error.is_none(),
        "turn.start 应成功：{:?}",
        success.error
    );
    let result: TurnStartResult =
        serde_json::from_value(success.result.expect("结果")).expect("解析");
    assert_eq!(result.final_response, "完成");
    let requests = provider.recorded_requests();
    let user_text = requests[0]
        .messages
        .iter()
        .find(|message| message.role == ChatRole::User)
        .and_then(|message| message.text())
        .unwrap_or_default();
    assert!(
        user_text.contains("<file path=\"notes.txt\">\nrpc-file-body\n</file>"),
        "{user_text}"
    );

    let failure = call_rpc(
        &service,
        &mut state,
        3,
        methods::TURN_START,
        serde_json::to_value(TurnStartParams {
            session_id: session_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch,
            prompt: "/missing".to_owned(),
            attachments: Vec::new(),
        })
        .expect("参数"),
    )
    .await;
    let error = failure.error.expect("未知命令应返回 RPC 错误");
    assert_eq!(error.code, JsonRpcErrorCode::INVALID_PARAMS);
    assert!(error.message.contains("未知斜杠命令"), "{}", error.message);
    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息");
    assert_eq!(messages.len(), 2, "失败 turn 不应写入用户消息");
}
