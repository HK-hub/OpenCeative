//! Driver 集成测试：超过保留条数的旧工具结果进入模型前被裁剪。

mod common;

use std::fs;
use std::sync::Arc;

use common::harness_support::{final_response, tool_response};
use common::{setup_session, temp_root};
use oc_core::harness::{
    AutoApprovalGateway, ChatProvider, ChatRole, Harness, HarnessSettings, MockProvider,
    StateMachineAgentLoop,
};
use oc_protocol::{ApprovalDecision, tools};

#[tokio::test]
async fn old_tool_results_are_pruned_before_model_request() {
    let root = temp_root("oc-context-prune");
    let (repositories, session_id) = setup_session(&root).await;
    let cwd = repositories
        .sessions
        .get_session(&session_id)
        .await
        .expect("读取会话")
        .expect("会话存在")
        .cwd;
    let large = format!("MARKER-{}", "x".repeat(5_000));
    fs::write(std::path::Path::new(&cwd).join("big.txt"), &large).expect("写入大文件");
    let mut responses: Vec<_> = (0..7)
        .map(|index| {
            tool_response(
                &format!("call-{index}"),
                tools::READ_FILE,
                r#"{"path":"big.txt"}"#,
            )
        })
        .collect();
    responses.push(final_response("完成"));
    let provider = Arc::new(MockProvider::new(responses));
    let settings = HarnessSettings {
        tool_result_keep_recent: 2,
        tool_result_prune_chars: 1_000,
        ..HarnessSettings::default()
    };
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let harness = Harness::new(
        &repositories,
        provider_dyn,
        settings,
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "读取文件多次".to_owned(), cancel_rx)
        .await
        .expect("turn 完成");

    let requests = provider.recorded_requests();
    let early_tool = requests[1]
        .messages
        .iter()
        .find(|message| message.role == ChatRole::Tool)
        .and_then(|message| message.text())
        .expect("首次工具结果");
    assert!(early_tool.contains("MARKER-"), "最近的工具结果不得裁剪");

    let last_request = requests.last().expect("最后一次模型请求");
    let tool_messages: Vec<Option<String>> = last_request
        .messages
        .iter()
        .filter(|message| message.role == ChatRole::Tool)
        .map(|message| message.text())
        .collect();
    assert_eq!(tool_messages.len(), 7);
    assert!(
        tool_messages[0]
            .as_deref()
            .is_some_and(|content| content.contains("较早的工具结果已裁剪")),
        "第 1 条旧结果应已裁剪"
    );
    for content in &tool_messages[5..] {
        assert!(
            content
                .as_deref()
                .is_some_and(|content| content.contains("MARKER-")),
            "最近 2 条结果必须保留完整内容"
        );
    }
}
