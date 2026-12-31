//! 多模态工具结果端到端测试：read_file 内联图片、持久化附件并投影进下一次模型请求。

mod common;

use std::fs;
use std::sync::Arc;

use common::harness_support::{final_response, tool_response};
use common::{setup_session, temp_root};
use oc_core::harness::{
    AutoApprovalGateway, ChatContentPart, ChatProvider, ChatRole, Harness, HarnessSettings,
    MockProvider, StateMachineAgentLoop,
};
use oc_protocol::{ApprovalDecision, MessageRole, tools};

const PNG_MAGIC: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x01];

#[tokio::test]
async fn read_file_inlines_image_and_projects_multimodal_tool_result() {
    let root = temp_root("oc-multimodal-tool-result");
    let (repositories, session_id) = setup_session(&root).await;
    let project_dir = root.join("project");
    fs::write(project_dir.join("image.png"), PNG_MAGIC).expect("写入测试图片");
    let provider = Arc::new(MockProvider::new(vec![
        tool_response("call-read", tools::READ_FILE, r#"{"path":"image.png"}"#),
        final_response("已查看图片"),
    ]));
    let harness = Harness::new(
        &repositories,
        provider.clone() as Arc<dyn ChatProvider>,
        HarnessSettings::default(),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "看一下图片".to_owned(), rx)
        .await
        .expect("turn 应完成");

    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 2);
    let tool_message = requests[1]
        .messages
        .iter()
        .find(|message| message.role == ChatRole::Tool)
        .expect("第二次请求应包含工具结果消息");
    assert!(
        tool_message
            .content
            .iter()
            .any(|part| matches!(part, ChatContentPart::Image { .. })),
        "工具结果应携带图片内容块"
    );

    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息");
    let persisted = messages
        .iter()
        .find(|message| message.role == MessageRole::Tool)
        .expect("应持久化工具消息");
    assert_eq!(persisted.attachments.len(), 1);
    assert_eq!(persisted.attachments[0].mime_type, "image/png");
    assert!(persisted.attachments[0].data_base64.is_some());
}
