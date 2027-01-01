//! 事件触发测试：规则校验、冷却去重、Hook 监听注入消息与会话唤醒。

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::harness_support::final_response;
use common::{setup_session, temp_root};
use oc_core::harness::event_trigger::{EventTriggerCreateRequest, EventTriggerError};
use oc_core::harness::{
    AutoApprovalGateway, ChatProvider, Harness, HarnessSettings, HookContext, HookEvent, HookScope,
    MockProvider, NotificationPayload,
};
use oc_protocol::ApprovalDecision;

async fn harness_with_responses(
    prefix: &str,
    responses: Vec<oc_core::harness::ChatResponse>,
) -> (Harness, String) {
    let root = temp_root(prefix);
    let (repositories, session_id) = setup_session(&root).await;
    let provider: Arc<dyn ChatProvider> = Arc::new(MockProvider::new(responses));
    let approvals = Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow));
    let harness = Harness::new(
        &repositories,
        provider,
        HarnessSettings::default(),
        approvals,
    )
    .expect("装配 Harness");
    (harness, session_id)
}

#[tokio::test]
async fn event_trigger_validates_event_name_and_prompt() {
    let (harness, session_id) =
        harness_with_responses("oc-event-trigger-validate", Vec::new()).await;
    let invalid_event = harness
        .event_triggers
        .create(EventTriggerCreateRequest {
            session_id: session_id.clone(),
            name: None,
            event_name: "NotAHookEvent".to_owned(),
            prompt: "汇总".to_owned(),
            cooldown_ms: None,
            enabled: None,
        })
        .await;
    assert!(matches!(
        invalid_event,
        Err(EventTriggerError::InvalidRequest(_))
    ));
    let empty_prompt = harness
        .event_triggers
        .create(EventTriggerCreateRequest {
            session_id: session_id.clone(),
            name: None,
            event_name: "stop".to_owned(),
            prompt: " ".to_owned(),
            cooldown_ms: None,
            enabled: None,
        })
        .await;
    assert!(matches!(
        empty_prompt,
        Err(EventTriggerError::InvalidRequest(_))
    ));
    let created = harness
        .event_triggers
        .create(EventTriggerCreateRequest {
            session_id: session_id.clone(),
            name: None,
            event_name: "stop".to_owned(),
            prompt: "检查最终答复".to_owned(),
            cooldown_ms: None,
            enabled: None,
        })
        .await
        .expect("创建规则");
    assert_eq!(created.event_name, "Stop");
    assert_eq!(created.cooldown_ms, 60_000);
    let listed = harness
        .event_triggers
        .list(&session_id)
        .await
        .expect("列出");
    assert_eq!(listed.len(), 1);
    assert!(
        harness
            .event_triggers
            .delete(&session_id, &created.id)
            .await
            .expect("删除")
    );
    assert!(
        harness
            .event_triggers
            .list(&session_id)
            .await
            .expect("空列表")
            .is_empty()
    );
}

#[tokio::test]
async fn event_trigger_hook_injects_prompt_once_per_cooldown() {
    let (harness, session_id) = harness_with_responses(
        "oc-event-trigger-dispatch",
        vec![final_response("已处理事件通知")],
    )
    .await;
    let trigger = harness
        .event_triggers
        .create(EventTriggerCreateRequest {
            session_id: session_id.clone(),
            name: Some("通知汇总".to_owned()),
            event_name: "Notification".to_owned(),
            prompt: "请汇总刚才的通知".to_owned(),
            cooldown_ms: Some(60_000),
            enabled: Some(true),
        })
        .await
        .expect("创建规则");
    let scope = HookScope::new(
        session_id.clone(),
        "",
        "",
        std::env::temp_dir().to_string_lossy().into_owned(),
    );
    let context = HookContext::notification(
        scope,
        NotificationPayload::new("test", "后台任务完成", Some(session_id.clone())),
    );
    harness.hooks.evaluate_async(&context).await;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let triggers = harness
            .event_triggers
            .list(&session_id)
            .await
            .expect("列出");
        if triggers
            .iter()
            .find(|item| item.id == trigger.id)
            .and_then(|item| item.last_fired_at_ms)
            .is_some()
        {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "事件触发未在期限内执行"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let messages = harness
        .repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息");
    assert!(
        messages
            .iter()
            .any(|message| message.content.contains("<event-trigger")),
        "应注入带标记的事件触发消息"
    );
    // 冷却窗口内再次分发不应重复触发。
    assert_eq!(
        harness
            .event_triggers
            .dispatch_event(&session_id, "Notification")
            .await
            .expect("重复分发"),
        0
    );
    let _ = HookEvent::Notification;
}
