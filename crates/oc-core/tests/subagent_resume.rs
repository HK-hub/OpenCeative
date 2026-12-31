//! 子代理续聊集成测试：复用同一子会话、持久化类型元数据并保留历史上下文。

mod common;

use std::sync::Arc;

use common::harness_support::{final_response, tool_response};
use common::{setup_session, temp_root};
use oc_core::harness::{
    AutoApprovalGateway, ChatProvider, Harness, HarnessSettings, MockProvider,
    StateMachineAgentLoop,
};
use oc_protocol::{ApprovalDecision, TurnResultStatus, tools};

#[tokio::test]
async fn subagent_resume_reuses_session_history_and_profile() {
    let root = temp_root("oc-subagent-resume");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call-spawn",
            tools::SUBAGENT,
            r#"{"description":"记住暗号","prompt":"请记住暗号 ALPHA 并确认"}"#,
        ),
        final_response("已记住暗号 ALPHA"),
        final_response("委托完成"),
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
    let first = driver
        .run_turn(&session_id, "派一个子代理".to_owned(), rx)
        .await
        .expect("首轮应完成");
    assert_eq!(first.status, TurnResultStatus::Completed);

    let sessions = repositories
        .sessions
        .list_sessions()
        .await
        .expect("列出会话");
    let children: Vec<_> = sessions
        .iter()
        .filter(|session| session.parent_session_id.as_deref() == Some(session_id.as_str()))
        .collect();
    assert_eq!(children.len(), 1, "应只创建一个子代理会话");
    let child = children[0];
    assert!(
        child.agent_profile.is_none(),
        "子代理类型不得复用 Agent Profile 列，避免与模式画像校验冲突"
    );

    provider.push_response(tool_response(
        "call-resume",
        tools::SUBAGENT_RESUME,
        &serde_json::json!({
            "session_id": child.id,
            "prompt": "之前让你记住的暗号是什么？"
        })
        .to_string(),
    ));
    provider.push_response(final_response("暗号是 ALPHA"));
    provider.push_response(final_response("子代理回答：ALPHA"));
    let (_tx2, rx2) = tokio::sync::watch::channel(false);
    let second = driver
        .run_turn(&session_id, "继续追问".to_owned(), rx2)
        .await
        .expect("续聊 turn 应完成");
    assert_eq!(second.status, TurnResultStatus::Completed);
    assert_eq!(second.final_response, "子代理回答：ALPHA");
    assert_eq!(
        provider.recorded_requests().len(),
        6,
        "两轮各包含父模型调用、子代理调用与父收尾调用"
    );
    let sessions_after = repositories
        .sessions
        .list_sessions()
        .await
        .expect("列出会话");
    assert_eq!(
        sessions_after.len(),
        sessions.len(),
        "续聊不得创建新的子代理会话"
    );
    let child_messages = repositories
        .messages
        .list_messages(&child.id)
        .await
        .expect("读取子会话消息");
    assert!(
        child_messages
            .iter()
            .any(|message| message.content.contains("ALPHA")),
        "续聊应保留子代理历史上下文"
    );
}
