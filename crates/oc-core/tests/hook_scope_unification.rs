//! HookScope 统一性集成测试：Turn 与工具 Hook 均携带完整会话/模型/Provider 作用域。

mod common;

use std::sync::{Arc, Mutex, PoisonError};

use common::harness_support::{final_response, tool_response};
use common::{setup_session, temp_root};
use oc_core::harness::{
    AutoApprovalGateway, ChatProvider, EventListener, HOOK_SESSION_END_REASON_SHUTDOWN, Harness,
    HarnessSettings, HookContext, HookEvent, HookFuture, HookOutcome, HookScope, MockProvider,
    StateMachineAgentLoop,
};
use oc_protocol::{ApprovalDecision, tools};

#[derive(Default)]
struct ScopeProbe {
    seen: Mutex<Vec<(HookEvent, HookScope)>>,
}

impl ScopeProbe {
    fn seen(&self) -> Vec<(HookEvent, HookScope)> {
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl EventListener for ScopeProbe {
    fn name(&self) -> &str {
        "scope-probe"
    }

    fn on_event<'a>(&'a self, context: &'a HookContext) -> HookFuture<'a, HookOutcome> {
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((context.event(), context.scope().clone()));
        Box::pin(async { HookOutcome::continue_() })
    }
}

#[tokio::test]
async fn turn_and_tool_hooks_receive_complete_scope() {
    let root = temp_root("oc-hook-scope-unification");
    let (repositories, session_id) = setup_session(&root).await;
    let session = repositories
        .sessions
        .get_session(&session_id)
        .await
        .expect("读取会话")
        .expect("会话存在");
    let settings = HarnessSettings::default();
    let expected_model = settings.default_model.clone();
    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call_todo",
            tools::TODO_WRITE,
            r#"{"items":[{"content":"检查"}]}"#,
        ),
        final_response("完成"),
    ]));
    let harness = Harness::new(
        &repositories,
        provider as Arc<dyn ChatProvider>,
        settings,
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    let probe = Arc::new(ScopeProbe::default());
    harness.hooks.register(probe.clone());
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "请检查".to_owned(), cancel_rx)
        .await
        .expect("turn 应完成");

    for event in [
        HookEvent::SessionStart,
        HookEvent::UserPromptSubmit,
        HookEvent::TurnStart,
        HookEvent::Stop,
        HookEvent::PreToolUse,
        HookEvent::PostToolUse,
    ] {
        let seen = probe.seen();
        let scope = seen
            .iter()
            .find(|(recorded, _)| *recorded == event)
            .map(|(_, scope)| scope)
            .unwrap_or_else(|| panic!("未记录事件 {event:?}"));
        assert_eq!(scope.session_id(), session_id.as_str(), "{event:?}");
        assert_eq!(
            scope.mode(),
            Some(session.mode.as_str()),
            "{event:?} 缺少 mode"
        );
        assert_eq!(
            scope.model(),
            Some(expected_model.as_str()),
            "{event:?} 缺少 model"
        );
        assert_eq!(scope.provider(), Some("mock"), "{event:?} 缺少 provider");
        assert_eq!(scope.cwd(), session.cwd.as_str(), "{event:?} cwd 不匹配");
    }

    harness
        .hooks
        .end_active_sessions(HOOK_SESSION_END_REASON_SHUTDOWN)
        .await;
    let seen = probe.seen();
    let scope = seen
        .iter()
        .rev()
        .find(|(recorded, _)| *recorded == HookEvent::SessionEnd)
        .map(|(_, scope)| scope)
        .expect("应记录 SessionEnd");
    assert_eq!(scope.mode(), Some(session.mode.as_str()));
    assert_eq!(scope.model(), Some(expected_model.as_str()));
    assert_eq!(scope.provider(), Some("mock"));
}
