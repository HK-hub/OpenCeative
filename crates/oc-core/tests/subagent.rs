//! 子代理（前台）集成测试：装配与策略、隔离上下文、只读类型与取消传播。

mod common;

use std::sync::Arc;

use common::harness_support::{final_response, tool_response};
use common::subagent_support::{RoutingProvider, events_of, harness_for, message_text, wait_until};
use common::{setup_session, temp_root};
use oc_core::SqliteDatabase;
use oc_core::harness::{
    ChatProvider, HarnessSettings, MockProvider, PolicyAction, PolicyEvaluator, PolicyInput,
    PolicyScope, RulePolicyEvaluator, StateMachineAgentLoop, default_code_rules,
};
use oc_protocol::{ApprovalRisk, EventKind, MessageRole, TurnResultStatus, tools};
use serde_json::json;
use tokio::sync::watch;

#[tokio::test]
async fn harness_registers_subagent_tools_and_default_policy() {
    let repositories = SqliteDatabase::open_in_memory()
        .await
        .expect("打开内存库")
        .repositories();
    let provider: Arc<dyn ChatProvider> = Arc::new(MockProvider::new(vec![]));
    let harness = harness_for(
        Arc::clone(&provider),
        HarnessSettings::default(),
        &repositories,
    )
    .await;
    let names = harness.tools.names();
    for expected in [
        tools::SUBAGENT,
        tools::SUBAGENT_LIST,
        tools::SUBAGENT_WAIT,
        tools::SUBAGENT_KILL,
    ] {
        assert!(
            names.iter().any(|name| name == expected),
            "缺少工具 {expected}"
        );
    }

    let mut disabled = HarnessSettings::default();
    disabled.subagent.enabled = false;
    let disabled_harness = harness_for(provider, disabled, &repositories).await;
    let disabled_names = disabled_harness.tools.names();
    for absent in [
        tools::SUBAGENT,
        tools::SUBAGENT_LIST,
        tools::SUBAGENT_WAIT,
        tools::SUBAGENT_KILL,
    ] {
        assert!(
            disabled_names.iter().all(|name| name != absent),
            "禁用后不应注册 {absent}"
        );
    }

    let engine = RulePolicyEvaluator::new(default_code_rules());
    let action_for = |name: &str, risk: ApprovalRisk| {
        engine
            .evaluate(&PolicyInput::new(
                name,
                risk,
                json!({}),
                ".",
                PolicyScope::default(),
            ))
            .action
    };
    assert_eq!(
        action_for(tools::SUBAGENT, ApprovalRisk::Medium),
        PolicyAction::Ask,
        "子代理委派默认需要审批"
    );
    for name in [
        tools::SUBAGENT_LIST,
        tools::SUBAGENT_WAIT,
        tools::SUBAGENT_KILL,
    ] {
        assert_eq!(
            action_for(name, ApprovalRisk::Low),
            PolicyAction::Allow,
            "{name} 默认放行"
        );
    }
}

#[tokio::test]
async fn foreground_subagent_runs_in_isolated_child_session() {
    let root = temp_root("oc-subagent-foreground");
    let (repositories, parent_session_id) = setup_session(&root).await;
    repositories
        .controllers
        .claim_controller(&parent_session_id, "client-a")
        .await
        .expect("认领父会话 controller");
    let parent = repositories
        .sessions
        .get_session(&parent_session_id)
        .await
        .expect("读取父会话")
        .expect("父会话存在");
    assert!(parent.controller.is_some());

    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call_sub",
            tools::SUBAGENT,
            r#"{"description":"调研模块","prompt":"请分析 src 的关键模块并回报"}"#,
        ),
        final_response("子代理结论: 42"),
        final_response("主代理已完成"),
    ]));
    let harness = harness_for(provider.clone(), HarnessSettings::default(), &repositories).await;
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_cancel_tx, cancel_rx) = watch::channel(false);
    let result = driver
        .run_turn(
            &parent_session_id,
            "父任务：请委派子代理".to_owned(),
            cancel_rx,
        )
        .await
        .expect("执行父 turn");
    assert_eq!(result.final_response, "主代理已完成");

    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 3, "父模型 → 子模型 → 父模型共 3 次请求");
    let child_request = &requests[1];
    let child_text = message_text(&child_request.messages);
    assert!(child_text.contains("请分析 src 的关键模块并回报"));
    assert!(
        !child_text.contains("父任务：请委派子代理"),
        "子请求不得包含父对话上下文"
    );
    assert!(
        child_text.contains("子代理执行契约"),
        "子请求应使用子代理系统提示词：{child_text}"
    );
    assert!(
        child_text.contains(parent.cwd.as_str()),
        "子提示词应注入工作区路径"
    );
    let child_tools: Vec<&str> = child_request
        .tools
        .iter()
        .map(|definition| definition.name.as_str())
        .collect();
    assert!(child_tools.contains(&"write_file"));
    assert!(
        child_tools.iter().all(|name| !name.starts_with("subagent")),
        "默认深度 1 下子代理不应暴露 subagent* 工具：{child_tools:?}"
    );

    let sessions = repositories.sessions.list_sessions().await.expect("列会话");
    assert_eq!(sessions.len(), 2);
    let child = sessions
        .iter()
        .find(|session| session.parent_session_id.as_deref() == Some(parent_session_id.as_str()))
        .expect("存在子会话");
    assert_eq!(child.delegation_depth, 1);
    assert_eq!(child.project_id, parent.project_id);
    assert_eq!(child.cwd, parent.cwd);
    assert_eq!(
        child.controller, parent.controller,
        "子会话继承父 controller 归属"
    );
    assert!(child.title.contains("调研模块"));
    assert!(child.worktree.is_none());

    let parent_events = events_of(&repositories, &parent_session_id).await;
    let started = parent_events
        .iter()
        .find(|event| event.kind == EventKind::SubagentStarted)
        .expect("SubagentStarted 事件");
    assert_eq!(started.payload["subagent_session_id"], child.id.as_str());
    assert_eq!(started.payload["subagent_type"], "general-purpose");
    assert_eq!(started.payload["description"], "调研模块");
    assert_eq!(started.payload["background"], false);
    let completed = parent_events
        .iter()
        .find(|event| event.kind == EventKind::SubagentCompleted)
        .expect("SubagentCompleted 事件");
    assert_eq!(completed.payload["status"], "succeeded");
    assert_eq!(completed.payload["background"], false);
    assert!(
        completed.payload["model_calls"].as_u64().unwrap_or(0) >= 1,
        "应记录子代理模型调用次数"
    );

    let child_events = events_of(&repositories, &child.id).await;
    for expected in [
        EventKind::SessionCreated,
        EventKind::TurnStarted,
        EventKind::TurnCompleted,
    ] {
        assert!(
            child_events.iter().any(|event| event.kind == expected),
            "子会话缺少事件 {expected:?}"
        );
    }
    let created = child_events
        .iter()
        .find(|event| event.kind == EventKind::SessionCreated)
        .expect("子会话 SessionCreated");
    assert_eq!(
        created.payload["parent_session_id"],
        parent_session_id.as_str()
    );
    assert_eq!(created.payload["delegation_depth"], 1);

    let child_messages = repositories
        .messages
        .list_messages(&child.id)
        .await
        .expect("子消息");
    assert!(child_messages.iter().any(|message| {
        message.role == MessageRole::User && message.content.contains("请分析 src 的关键模块并回报")
    }));
    assert!(child_messages.iter().any(|message| {
        message.role == MessageRole::Assistant && message.content.contains("子代理结论: 42")
    }));

    let parent_messages = repositories
        .messages
        .list_messages(&parent_session_id)
        .await
        .expect("父消息");
    let tool_message = parent_messages
        .iter()
        .find(|message| {
            message.role == MessageRole::Tool && message.tool_call_id.as_deref() == Some("call_sub")
        })
        .expect("父会话应有子代理工具结果");
    assert!(tool_message.content.contains("子代理已完成"));
    assert!(tool_message.content.contains("子代理结论: 42"));
    assert!(tool_message.content.contains(child.id.as_str()));
}

#[tokio::test]
async fn subagent_tool_model_override_applies_to_child_requests() {
    let root = temp_root("oc-subagent-model-override");
    let (repositories, parent_session_id) = setup_session(&root).await;
    repositories
        .controllers
        .claim_controller(&parent_session_id, "client-a")
        .await
        .expect("认领父会话 controller");
    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call_sub",
            tools::SUBAGENT,
            r#"{"description":"模型覆盖","prompt":"请回答 1","model":"custom-child-model"}"#,
        ),
        final_response("子代理完成"),
        final_response("主代理完成"),
    ]));
    let harness = harness_for(provider.clone(), HarnessSettings::default(), &repositories).await;
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_cancel_tx, cancel_rx) = watch::channel(false);
    driver
        .run_turn(&parent_session_id, "测试模型覆盖".to_owned(), cancel_rx)
        .await
        .expect("执行父 turn");
    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[1].model, "custom-child-model");
}

#[tokio::test]
async fn explore_profile_enforces_read_only_tools() {
    let root = temp_root("oc-subagent-explore");
    let (repositories, parent_session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call_sub",
            tools::SUBAGENT,
            r#"{"description":"探索结构","prompt":"列出项目结构","subagent_type":"explore"}"#,
        ),
        tool_response(
            "call_write",
            tools::WRITE_FILE,
            r#"{"path":"should_not_exist.txt","content":"x"}"#,
        ),
        final_response("只读探索完成"),
        final_response("主代理完成"),
    ]));
    let harness = harness_for(provider.clone(), HarnessSettings::default(), &repositories).await;
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_cancel_tx, cancel_rx) = watch::channel(false);
    let result = driver
        .run_turn(&parent_session_id, "父任务：探索仓库".to_owned(), cancel_rx)
        .await
        .expect("执行父 turn");
    assert_eq!(result.final_response, "主代理完成");

    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 4, "父→子→（子工具后）子→父 共 4 次请求");
    let child_tools: Vec<&str> = requests[1]
        .tools
        .iter()
        .map(|definition| definition.name.as_str())
        .collect();
    assert!(child_tools.contains(&"read_file"));
    assert!(child_tools.contains(&"grep"));
    for forbidden in [
        "write_file",
        "edit_file",
        "delete_file",
        "move_file",
        "run_command",
        "subagent",
    ] {
        assert!(
            !child_tools.contains(&forbidden),
            "explore 不应暴露 {forbidden}：{child_tools:?}"
        );
    }
    let followup = message_text(&requests[2].messages);
    assert!(
        followup.contains("工具不在本步骤工具快照中") && followup.contains("write_file"),
        "子代理调用未进入步骤快照的写工具应被拒绝：{followup}"
    );
    assert!(
        !root.join("project").join("should_not_exist.txt").exists(),
        "explore 不得写入文件"
    );
}

#[tokio::test]
async fn foreground_cancellation_propagates_to_child_turn() {
    let root = temp_root("oc-subagent-cancel");
    let (repositories, parent_session_id) = setup_session(&root).await;
    let provider = Arc::new(RoutingProvider::new(vec![(
        "父任务：取消测试",
        tool_response(
            "call_sub",
            tools::SUBAGENT,
            r#"{"description":"阻塞子任务","prompt":"子代理任务-阻塞","subagent_type":"general-purpose"}"#,
        ),
    )]));
    provider.block_on("子代理任务-阻塞", Arc::new(tokio::sync::Notify::new()));
    let harness = harness_for(provider.clone(), HarnessSettings::default(), &repositories).await;
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (cancel_tx, cancel_rx) = watch::channel(false);
    let session_for_task = parent_session_id.clone();
    let turn = tokio::spawn(async move {
        driver
            .run_turn(&session_for_task, "父任务：取消测试".to_owned(), cancel_rx)
            .await
    });
    wait_until(5_000, || {
        let provider = Arc::clone(&provider);
        async move { provider.requests().len() >= 2 }
    })
    .await;
    cancel_tx.send(true).expect("发送取消信号");
    let result = turn.await.expect("等待父 turn 任务").expect("父 turn 返回");
    assert_eq!(result.status, TurnResultStatus::Cancelled);

    let sessions = repositories.sessions.list_sessions().await.expect("列会话");
    let child = sessions
        .iter()
        .find(|session| session.parent_session_id.as_deref() == Some(parent_session_id.as_str()))
        .expect("子会话存在");
    let child_events = events_of(&repositories, &child.id).await;
    assert!(
        child_events
            .iter()
            .any(|event| event.kind == EventKind::TurnCancelled),
        "父取消必须传播为子 turn 取消"
    );
}
