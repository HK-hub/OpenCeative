//! 子代理 fork 上下文测试：父会话消息复制进子会话并进入模型请求。

mod common;

use std::sync::Arc;

use common::harness_support::final_response;
use common::{setup_session, temp_root};
use oc_core::domain::models::MessageDraft;
use oc_core::harness::{
    AutoApprovalGateway, ChatProvider, Harness, HarnessSettings, MockProvider,
    NativeExecutionEnvironment, ToolContext,
};
use oc_protocol::{ApprovalDecision, MessageRole, tools};

#[tokio::test]
async fn subagent_fork_context_copies_parent_messages() {
    let root = temp_root("oc-subagent-fork");
    let (repositories, session_id) = setup_session(&root).await;
    repositories
        .messages
        .append_message(MessageDraft::text(
            &session_id,
            MessageRole::User,
            "父会话关键事实：ALPHA-42",
        ))
        .await
        .expect("写入父消息");
    repositories
        .messages
        .append_message(MessageDraft::text(
            &session_id,
            MessageRole::Assistant,
            "已记录 ALPHA-42",
        ))
        .await
        .expect("写入父回复");
    let provider = Arc::new(MockProvider::new(vec![final_response("子代理完成")]));
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let harness = Harness::new(
        &repositories,
        provider_dyn,
        HarnessSettings::default(),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    let tool = harness.tools.get(tools::SUBAGENT).expect("subagent 工具");
    let (_tx, cancel) = tokio::sync::watch::channel(false);
    let cwd = repositories
        .sessions
        .get_session(&session_id)
        .await
        .expect("读取会话")
        .expect("会话存在")
        .cwd;
    let context = ToolContext::new(
        &cwd,
        Arc::new(HarnessSettings::default()),
        cancel,
        Arc::new(NativeExecutionEnvironment),
    )
    .expect("工具上下文")
    .with_session_id(session_id);
    let output = tool
        .execute(
            &context,
            serde_json::json!({
                "description": "fork 子任务",
                "prompt": "总结父会话事实",
                "subagent_type": "general-purpose",
                "fork_context": true
            }),
        )
        .await
        .expect("子代理执行");
    assert!(!output.is_error, "{}", output.content);
    let request = provider
        .recorded_requests()
        .into_iter()
        .next()
        .expect("子代理模型请求");
    let joined = request
        .messages
        .iter()
        .filter_map(|message| message.content.as_deref())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(joined.contains("父会话关键事实：ALPHA-42"), "{joined}");
    assert!(joined.contains("已记录 ALPHA-42"), "{joined}");
}
