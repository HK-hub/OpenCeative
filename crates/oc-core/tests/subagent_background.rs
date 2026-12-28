//! 子代理（后台）集成测试：完成通知/自动唤醒、忙碌父会话注入、list/wait/kill 与并发上限。

mod common;

use std::path::Path;
use std::sync::Arc;

use common::harness_support::{final_response, tool_response};
use common::subagent_support::{
    RoutingProvider, events_of, harness_for, request_text, tool_context, wait_until,
};
use common::{setup_session, temp_root};
use oc_core::Repositories;
use oc_core::harness::{HarnessSettings, StateMachineAgentLoop};
use oc_protocol::{EventKind, MessageRole, tools};
use serde_json::json;
use tokio::sync::{Notify, watch};

async fn child_session_id(repositories: &Repositories, parent_id: &str) -> String {
    events_of(repositories, parent_id)
        .await
        .into_iter()
        .find(|event| event.kind == EventKind::SubagentStarted)
        .and_then(|event| {
            event.payload["subagent_session_id"]
                .as_str()
                .map(str::to_owned)
        })
        .expect("SubagentStarted 事件应包含子会话 id")
}

async fn wait_child_request(provider: &Arc<RoutingProvider>, key: &str) {
    wait_until(5_000, || {
        let provider = Arc::clone(provider);
        let key = key.to_owned();
        async move {
            provider
                .requests()
                .iter()
                .any(|request| request_text(request).contains(&key))
        }
    })
    .await;
}

async fn parent_context(
    root: &Path,
    parent_session_id: &str,
) -> (oc_core::harness::ToolContext, watch::Sender<bool>) {
    tool_context(
        root,
        Some(parent_session_id),
        Arc::new(HarnessSettings::default()),
    )
}

#[tokio::test]
async fn background_subagent_injects_result_and_wakes_idle_parent() {
    let root = temp_root("oc-subagent-bg-wake");
    let (repositories, parent_session_id) = setup_session(&root).await;
    let release = Arc::new(Notify::new());
    let provider = Arc::new(RoutingProvider::new(vec![
        (
            "父任务：后台委派",
            tool_response(
                "call_bg",
                tools::SUBAGENT,
                r#"{"description":"后台分析","prompt":"子代理任务：后台分析 42","subagent_type":"explore","run_in_background":true}"#,
            ),
        ),
        ("父任务：后台委派", final_response("主代理继续完成")),
        ("子代理任务：后台分析 42", final_response("后台结论: 42")),
        ("<subagent-result", final_response("已收到后台通知")),
    ]));
    provider.block_on("子代理任务：后台分析 42", Arc::clone(&release));
    let harness = harness_for(provider.clone(), HarnessSettings::default(), &repositories).await;
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_cancel_tx, cancel_rx) = watch::channel(false);
    let first = driver
        .run_turn(&parent_session_id, "父任务：后台委派".to_owned(), cancel_rx)
        .await
        .expect("父 turn 完成");
    assert_eq!(first.final_response, "主代理继续完成");

    wait_child_request(&provider, "子代理任务：后台分析 42").await;
    let child_id = child_session_id(&repositories, &parent_session_id).await;
    release.notify_one();
    wait_until(5_000, || {
        let repositories = repositories.clone();
        let parent = parent_session_id.clone();
        async move {
            let events = repositories
                .events
                .list_events(&parent, 0, 100)
                .await
                .expect("读取父事件")
                .events;
            events
                .iter()
                .filter(|event| event.kind == EventKind::TurnCompleted)
                .count()
                >= 2
        }
    })
    .await;

    let requests = provider.requests();
    let child_request = requests
        .iter()
        .find(|request| request_text(request).contains("子代理任务：后台分析 42"))
        .expect("存在子代理请求");
    let child_tools: Vec<&str> = child_request
        .tools
        .iter()
        .map(|definition| definition.name.as_str())
        .collect();
    assert!(child_tools.contains(&"read_file"));
    assert!(child_tools.contains(&"grep"));
    assert!(child_tools.iter().all(|name| !name.starts_with("subagent")));
    assert!(!child_tools.contains(&"write_file"));
    let wake_request = requests
        .iter()
        .find(|request| request_text(request).contains("<subagent-result"))
        .expect("父会话空闲时应被唤醒并读取注入通知");
    let wake_text = request_text(wake_request);
    assert!(wake_text.contains("后台结论: 42"), "{wake_text}");
    assert!(wake_text.contains("status=\"succeeded\""), "{wake_text}");

    let parent_events = events_of(&repositories, &parent_session_id).await;
    assert_eq!(
        parent_events
            .iter()
            .filter(|event| event.kind == EventKind::TurnStarted)
            .count(),
        2,
        "首次 turn + 后台完成唤醒 turn"
    );
    let completed = parent_events
        .iter()
        .find(|event| event.kind == EventKind::SubagentCompleted)
        .expect("SubagentCompleted 事件");
    assert_eq!(completed.payload["subagent_session_id"], child_id.as_str());
    assert_eq!(completed.payload["status"], "succeeded");
    assert_eq!(completed.payload["background"], true);
    assert!(completed.payload["model_calls"].as_u64().unwrap_or(0) >= 1);

    let parent_messages = repositories
        .messages
        .list_messages(&parent_session_id)
        .await
        .expect("父消息");
    assert!(
        parent_messages.iter().any(|message| {
            message.role == MessageRole::User
                && message.content.contains("<subagent-result")
                && message.content.contains("后台结论: 42")
        }),
        "父会话应包含 harness 注入的子代理结果消息"
    );
    assert!(parent_messages.iter().any(|message| {
        message.role == MessageRole::Assistant && message.content.contains("已收到后台通知")
    }));
    let tool_message = parent_messages
        .iter()
        .find(|message| {
            message.role == MessageRole::Tool && message.tool_call_id.as_deref() == Some("call_bg")
        })
        .expect("父会话应包含后台启动工具结果");
    assert!(tool_message.content.contains("子代理已在后台启动"));
    assert!(tool_message.content.contains(&child_id));

    let sessions = repositories.sessions.list_sessions().await.expect("列会话");
    let child = sessions
        .iter()
        .find(|session| session.id == child_id)
        .expect("子会话存在");
    assert_eq!(
        child.parent_session_id.as_deref(),
        Some(parent_session_id.as_str())
    );
    assert_eq!(child.delegation_depth, 1);
    let child_messages = repositories
        .messages
        .list_messages(&child_id)
        .await
        .expect("子消息");
    assert!(child_messages.iter().any(|message| {
        message.role == MessageRole::Assistant && message.content.contains("后台结论: 42")
    }));

    let (context, _tool_cancel_tx) = parent_context(&root, &parent_session_id).await;
    let wait = harness
        .tools
        .get(tools::SUBAGENT_WAIT)
        .expect("注册 subagent_wait");
    let waited = wait
        .execute(&context, json!({"session_ids": [child_id], "wait_ms": 0}))
        .await
        .expect("等待已完成子代理");
    assert!(
        waited.content.contains("status=succeeded"),
        "{}",
        waited.content
    );
    assert!(
        waited.content.contains("后台结论: 42"),
        "{}",
        waited.content
    );
    let kill = harness
        .tools
        .get(tools::SUBAGENT_KILL)
        .expect("注册 subagent_kill");
    let killed = kill
        .execute(&context, json!({"session_id": child_id}))
        .await
        .expect("终止已结束子代理");
    assert!(killed.is_error, "已结束子代理不应被再次终止");
}

#[tokio::test]
async fn background_completion_injects_message_into_busy_parent_without_new_turn() {
    let root = temp_root("oc-subagent-bg-busy");
    let (repositories, parent_session_id) = setup_session(&root).await;
    let release = Arc::new(Notify::new());
    let provider = Arc::new(RoutingProvider::new(vec![
        (
            "父任务：忙碌注入",
            tool_response(
                "call_bg",
                tools::SUBAGENT,
                r#"{"description":"忙碌注入","prompt":"子代理任务：忙碌注入","subagent_type":"explore","run_in_background":true}"#,
            ),
        ),
        ("父任务：忙碌注入", final_response("主代理完成")),
        ("子代理任务：忙碌注入", final_response("忙碌期后台结论")),
        ("<subagent-result", final_response("不应被唤醒")),
    ]));
    provider.block_on("子代理任务：忙碌注入", Arc::clone(&release));
    let harness = harness_for(provider.clone(), HarnessSettings::default(), &repositories).await;
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_cancel_tx, cancel_rx) = watch::channel(false);
    let first = driver
        .run_turn(&parent_session_id, "父任务：忙碌注入".to_owned(), cancel_rx)
        .await
        .expect("父 turn 完成");
    assert_eq!(first.final_response, "主代理完成");
    wait_child_request(&provider, "子代理任务：忙碌注入").await;

    let (_wake_cancel, guard) = harness
        .turns
        .try_start(&parent_session_id)
        .expect("占用父会话模拟活动 turn");
    release.notify_one();
    wait_until(5_000, || {
        let repositories = repositories.clone();
        let parent = parent_session_id.clone();
        async move {
            let events = repositories
                .events
                .list_events(&parent, 0, 100)
                .await
                .expect("读取父事件")
                .events;
            let completed = events
                .iter()
                .any(|event| event.kind == EventKind::SubagentCompleted);
            let messages = repositories
                .messages
                .list_messages(&parent)
                .await
                .expect("读取父消息");
            completed
                && messages.iter().any(|message| {
                    message.role == MessageRole::User && message.content.contains("忙碌期后台结论")
                })
        }
    })
    .await;

    let events = events_of(&repositories, &parent_session_id).await;
    assert_eq!(
        events
            .iter()
            .filter(|event| event.kind == EventKind::TurnStarted)
            .count(),
        1,
        "父会话忙时不得额外开启新 turn"
    );
    let requests = provider.requests();
    assert_eq!(
        requests.len(),
        3,
        "应为父 turn 两次模型调用 + 子请求，不应触发唤醒请求"
    );
    assert!(
        requests
            .iter()
            .all(|request| !request_text(request).contains("<subagent-result")),
        "忙碌父会话不应被自动唤醒处理通知"
    );
    drop(guard);
}

#[tokio::test]
async fn background_subagent_list_wait_and_kill_manage_running_task() {
    let root = temp_root("oc-subagent-bg-manage");
    let (repositories, parent_session_id) = setup_session(&root).await;
    let release = Arc::new(Notify::new());
    let provider = Arc::new(RoutingProvider::new(vec![
        (
            "父任务：后台管理",
            tool_response(
                "call_bg",
                tools::SUBAGENT,
                r#"{"description":"长运行子代理","prompt":"子代理任务：长运行","subagent_type":"general-purpose","run_in_background":true}"#,
            ),
        ),
        ("父任务：后台管理", final_response("主代理完成")),
        ("子代理任务：长运行", final_response("长任务结论")),
        ("<subagent-result", final_response("已收到终止通知")),
    ]));
    provider.block_on("子代理任务：长运行", Arc::clone(&release));
    let harness = harness_for(provider.clone(), HarnessSettings::default(), &repositories).await;
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_cancel_tx, cancel_rx) = watch::channel(false);
    driver
        .run_turn(&parent_session_id, "父任务：后台管理".to_owned(), cancel_rx)
        .await
        .expect("父 turn 完成");
    wait_child_request(&provider, "子代理任务：长运行").await;
    let child_id = child_session_id(&repositories, &parent_session_id).await;

    let (context, _tool_cancel_tx) = parent_context(&root, &parent_session_id).await;
    let list = harness
        .tools
        .get(tools::SUBAGENT_LIST)
        .expect("注册 subagent_list");
    let listed = list.execute(&context, json!({})).await.expect("list");
    assert!(
        listed.content.contains(&child_id)
            && listed.content.contains("running")
            && listed.content.contains("general-purpose"),
        "{}",
        listed.content
    );

    let wait = harness
        .tools
        .get(tools::SUBAGENT_WAIT)
        .expect("注册 subagent_wait");
    let snapshot = wait
        .execute(&context, json!({"session_ids": [child_id], "wait_ms": 0}))
        .await
        .expect("非阻塞等待快照");
    assert!(
        snapshot.content.contains(&child_id) && snapshot.content.contains("status=running"),
        "{}",
        snapshot.content
    );

    let kill = harness
        .tools
        .get(tools::SUBAGENT_KILL)
        .expect("注册 subagent_kill");
    let killed = kill
        .execute(&context, json!({"session_id": child_id}))
        .await
        .expect("终止子代理");
    assert!(!killed.is_error, "{}", killed.content);
    let killed_again = kill
        .execute(&context, json!({"session_id": child_id}))
        .await
        .expect("重复终止");
    assert!(killed_again.is_error, "重复终止应提示错误");

    let waited = wait
        .execute(
            &context,
            json!({"session_ids": [child_id], "wait_ms": 5_000}),
        )
        .await
        .expect("等待终止终态");
    assert!(
        waited.content.contains("status=cancelled"),
        "{}",
        waited.content
    );
    let listed_after = list.execute(&context, json!({})).await.expect("list after");
    assert!(listed_after.content.contains("cancelled"));
    wait_until(5_000, || {
        let repositories = repositories.clone();
        let parent = parent_session_id.clone();
        async move {
            repositories
                .events
                .list_events(&parent, 0, 100)
                .await
                .expect("读取父事件")
                .events
                .iter()
                .any(|event| {
                    event.kind == EventKind::SubagentCompleted
                        && event.payload["status"] == "cancelled"
                })
        }
    })
    .await;
}

#[tokio::test]
async fn concurrency_limit_rejects_extra_subagent() {
    let root = temp_root("oc-subagent-bg-limit");
    let (repositories, parent_session_id) = setup_session(&root).await;
    let release = Arc::new(Notify::new());
    let provider = Arc::new(RoutingProvider::new(vec![
        (
            "父任务：并发上限",
            tool_response(
                "call_bg",
                tools::SUBAGENT,
                r#"{"description":"占满槽位","prompt":"子代理任务：占满槽位","subagent_type":"general-purpose","run_in_background":true}"#,
            ),
        ),
        ("父任务：并发上限", final_response("主代理完成")),
        ("子代理任务：占满槽位", final_response("子代理结论")),
        ("<subagent-result", final_response("收到")),
    ]));
    provider.block_on("子代理任务：占满槽位", Arc::clone(&release));
    let mut settings = HarnessSettings::default();
    settings.subagent.max_concurrent = 1;
    let harness = harness_for(provider.clone(), settings, &repositories).await;
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_cancel_tx, cancel_rx) = watch::channel(false);
    driver
        .run_turn(&parent_session_id, "父任务：并发上限".to_owned(), cancel_rx)
        .await
        .expect("父 turn 完成");
    wait_child_request(&provider, "子代理任务：占满槽位").await;

    let (context, _tool_cancel_tx) = parent_context(&root, &parent_session_id).await;
    let subagent = harness.tools.get(tools::SUBAGENT).expect("注册 subagent");
    let rejected = subagent
        .execute(
            &context,
            json!({"description":"第二个","prompt":"第二个子任务","run_in_background":true}),
        )
        .await
        .expect_err("超过并发上限必须拒绝");
    assert!(
        rejected.to_string().contains("并发子代理数量已达上限"),
        "{rejected}"
    );

    let child_id = child_session_id(&repositories, &parent_session_id).await;
    let kill = harness
        .tools
        .get(tools::SUBAGENT_KILL)
        .expect("注册 subagent_kill");
    let killed = kill
        .execute(&context, json!({"session_id": child_id}))
        .await
        .expect("清理运行中子代理");
    assert!(!killed.is_error, "{}", killed.content);
    let wait = harness
        .tools
        .get(tools::SUBAGENT_WAIT)
        .expect("注册 subagent_wait");
    let waited = wait
        .execute(
            &context,
            json!({"session_ids": [child_id], "wait_ms": 5_000}),
        )
        .await
        .expect("等待清理完成");
    assert!(
        waited.content.contains("status=cancelled"),
        "{}",
        waited.content
    );
}
