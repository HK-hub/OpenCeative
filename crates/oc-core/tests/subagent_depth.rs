//! 子代理（深度与参数校验）集成测试：默认深度限制、两层委派与请求校验。

mod common;

use std::sync::Arc;

use common::harness_support::{final_response, tool_response};
use common::subagent_support::{harness_for, tool_context};
use common::{setup_session, temp_root};
use oc_core::harness::{ChatProvider, HarnessSettings, MockProvider, StateMachineAgentLoop};
use oc_protocol::{MessageRole, tools};
use serde_json::json;
use tokio::sync::watch;

#[tokio::test]
async fn default_depth_limit_blocks_nested_delegation() {
    let root = temp_root("oc-subagent-depth");
    let (repositories, parent_session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call_sub",
            tools::SUBAGENT,
            r#"{"description":"子任务A","prompt":"完成子任务A"}"#,
        ),
        tool_response(
            "call_nested",
            tools::SUBAGENT,
            r#"{"description":"孙任务","prompt":"孙代理任务"}"#,
        ),
        final_response("子代理完成A"),
        final_response("主代理完成"),
    ]));
    let harness = harness_for(provider.clone(), HarnessSettings::default(), &repositories).await;
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_cancel_tx, cancel_rx) = watch::channel(false);
    let result = driver
        .run_turn(&parent_session_id, "父任务：嵌套测试".to_owned(), cancel_rx)
        .await
        .expect("执行父 turn");
    assert_eq!(result.final_response, "主代理完成");

    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 4);
    assert!(
        requests[1]
            .tools
            .iter()
            .all(|definition| !definition.name.starts_with("subagent")),
        "默认深度 1 下子代理不得看到 subagent* 工具"
    );
    let child_followup = common::subagent_support::message_text(&requests[2].messages);
    assert!(
        child_followup.contains("工具不在本步骤工具快照中") && child_followup.contains("subagent"),
        "子代理尝试嵌套委派应被拒绝：{child_followup}"
    );
    let sessions = repositories.sessions.list_sessions().await.expect("列会话");
    assert_eq!(sessions.len(), 2, "嵌套被拒绝，不应创建孙会话");
}

#[tokio::test]
async fn depth_two_allows_grandchild_and_stops_at_limit() {
    let root = temp_root("oc-subagent-depth2");
    let (repositories, parent_session_id) = setup_session(&root).await;
    let mut settings = HarnessSettings::default();
    settings.subagent.max_depth = 2;
    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call_child",
            tools::SUBAGENT,
            r#"{"description":"子代理A","prompt":"委派孙代理"}"#,
        ),
        tool_response(
            "call_grand",
            tools::SUBAGENT,
            r#"{"description":"孙代理B","prompt":"完成孙任务"}"#,
        ),
        final_response("孙代理结论"),
        final_response("子代理结论A"),
        final_response("主代理完成"),
    ]));
    let harness = harness_for(provider.clone(), settings, &repositories).await;
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_cancel_tx, cancel_rx) = watch::channel(false);
    let result = driver
        .run_turn(&parent_session_id, "父任务：两层委派".to_owned(), cancel_rx)
        .await
        .expect("执行父 turn");
    assert_eq!(result.final_response, "主代理完成");

    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 5);
    assert!(
        requests[1]
            .tools
            .iter()
            .any(|definition| definition.name == tools::SUBAGENT),
        "depth=1 的子代理在 max_depth=2 时应可继续委派"
    );
    assert!(
        requests[2]
            .tools
            .iter()
            .all(|definition| !definition.name.starts_with("subagent")),
        "depth=2 的孙代理不得再看到 subagent* 工具"
    );
    let sessions = repositories.sessions.list_sessions().await.expect("列会话");
    assert_eq!(sessions.len(), 3);
    let mut depths: Vec<u32> = sessions
        .iter()
        .map(|session| session.delegation_depth)
        .collect();
    depths.sort_unstable();
    assert_eq!(depths, vec![0, 1, 2]);

    let grandchild = sessions
        .iter()
        .find(|session| session.delegation_depth == 2)
        .expect("孙会话存在");
    let grand_messages = repositories
        .messages
        .list_messages(&grandchild.id)
        .await
        .expect("孙消息");
    assert!(grand_messages.iter().any(|message| {
        message.role == MessageRole::Assistant && message.content.contains("孙代理结论")
    }));
    let child = sessions
        .iter()
        .find(|session| session.delegation_depth == 1)
        .expect("子会话存在");
    let child_messages = repositories
        .messages
        .list_messages(&child.id)
        .await
        .expect("子消息");
    assert!(child_messages.iter().any(|message| {
        message.role == MessageRole::Tool && message.content.contains("孙代理结论")
    }));
}

#[tokio::test]
async fn subagent_tool_validates_requests_and_missing_context() {
    let root = temp_root("oc-subagent-invalid");
    let (repositories, session_id) = setup_session(&root).await;
    let provider: Arc<dyn ChatProvider> = Arc::new(MockProvider::new(vec![]));
    let harness = harness_for(provider, HarnessSettings::default(), &repositories).await;
    let settings = Arc::new(HarnessSettings::default());
    let (context, _cancel_tx) = tool_context(&root, Some(&session_id), Arc::clone(&settings));
    let subagent = harness.tools.get(tools::SUBAGENT).expect("注册 subagent");

    let unknown = subagent
        .execute(
            &context,
            json!({"description":"x","prompt":"y","subagent_type":"nope"}),
        )
        .await
        .expect_err("未知类型必须拒绝");
    assert!(unknown.to_string().contains("未知子代理类型"), "{unknown}");
    assert!(
        unknown.to_string().contains("explore"),
        "错误应列出可用类型：{unknown}"
    );

    let empty_prompt = subagent
        .execute(&context, json!({"description":"x","prompt":"   "}))
        .await
        .expect_err("空 prompt 必须拒绝");
    assert!(
        empty_prompt.to_string().contains("prompt"),
        "{empty_prompt}"
    );

    let too_long = subagent
        .execute(
            &context,
            json!({"description":"长".repeat(201), "prompt":"y"}),
        )
        .await
        .expect_err("超长描述必须拒绝");
    assert!(too_long.to_string().contains("description"), "{too_long}");

    let (no_session, _tx2) = tool_context(&root, None, Arc::clone(&settings));
    let missing = subagent
        .execute(&no_session, json!({"description":"x","prompt":"y"}))
        .await
        .expect_err("缺少会话必须拒绝");
    assert!(missing.to_string().contains("会话"), "{missing}");

    let (missing_context, _tx3) =
        tool_context(&root, Some("missing-session"), Arc::clone(&settings));
    let not_found = subagent
        .execute(&missing_context, json!({"description":"x","prompt":"y"}))
        .await
        .expect_err("父会话不存在必须拒绝");
    assert!(
        not_found.to_string().contains("父会话不存在"),
        "{not_found}"
    );
    assert_eq!(
        repositories
            .sessions
            .list_sessions()
            .await
            .expect("列会话")
            .len(),
        1,
        "失败不得创建子会话"
    );

    let wait = harness
        .tools
        .get(tools::SUBAGENT_WAIT)
        .expect("注册 subagent_wait");
    let too_long_wait = wait
        .execute(&context, json!({"wait_ms": 999_999_999_u64}))
        .await
        .expect_err("wait_ms 超限必须拒绝");
    assert!(
        too_long_wait.to_string().contains("wait_ms"),
        "{too_long_wait}"
    );
    let unknown_wait = wait
        .execute(
            &context,
            json!({"session_ids": ["missing-child"], "wait_ms": 0}),
        )
        .await
        .expect_err("未知子代理必须拒绝");
    assert!(
        unknown_wait.to_string().contains("不存在或不属于"),
        "{unknown_wait}"
    );

    let kill = harness
        .tools
        .get(tools::SUBAGENT_KILL)
        .expect("注册 subagent_kill");
    let killed = kill
        .execute(&context, json!({"session_id": "missing-child"}))
        .await
        .expect("执行 kill");
    assert!(killed.is_error);
    let list = harness
        .tools
        .get(tools::SUBAGENT_LIST)
        .expect("注册 subagent_list");
    let listed = list.execute(&context, json!({})).await.expect("执行 list");
    assert!(!listed.is_error);
    assert!(listed.content.contains("没有后台子代理"));
}
