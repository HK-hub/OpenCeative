//! SessionSummary 投影集成测试：同事务折叠、重建一致、版本失效自愈、RPC 与 AgentLoop 接入。

mod common;

use std::sync::Arc;

use common::harness_support::final_response;
use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::CoreService;
use oc_core::Repositories;
use oc_core::StoreError;
use oc_core::domain::models::MessageDraft;
use oc_core::domain::projection::session_summary::{
    SESSION_SUMMARY_SCHEMA_VERSION, SessionSummaryRecord,
};
use oc_core::harness::{
    AgentLoopDeps, AutoApprovalGateway, ChatProvider, HarnessSettings, HookRegistry,
    InMemoryToolRegistry, MockProvider, RulePolicyEvaluator, StateMachineAgentLoop,
    default_code_rules,
};
use oc_protocol::{
    Event, EventKind, JsonRpcErrorCode, MessageRole, RequestId, RpcRequest, SessionIdParams,
    SessionSummaryResult, methods,
};
use serde_json::json;

fn driver(repositories: &Repositories, provider: Arc<MockProvider>) -> StateMachineAgentLoop {
    let provider: Arc<dyn ChatProvider> = provider;
    StateMachineAgentLoop::new(AgentLoopDeps {
        repositories: repositories.clone(),
        provider,
        tools: Arc::new(InMemoryToolRegistry::builtin_code()),
        policy: Arc::new(RulePolicyEvaluator::new(default_code_rules())),
        approvals: Arc::new(AutoApprovalGateway::new(
            oc_protocol::ApprovalDecision::Allow,
        )),
        settings: Arc::new(HarnessSettings::default()),
        hooks: Arc::new(HookRegistry::empty()),
    })
}

#[tokio::test]
async fn events_written_through_repositories_fold_into_summary() {
    let root = temp_root("oc-proj-fold");
    let (repositories, session_id) = setup_session(&root).await;
    let initial = repositories
        .session_summaries
        .get(&session_id)
        .await
        .expect("读取摘要")
        .expect("会话创建后应生成摘要");
    assert_eq!(initial.schema_version, SESSION_SUMMARY_SCHEMA_VERSION);
    assert_eq!(initial.summary.title, "test");
    assert_eq!(initial.summary.last_event_seq, 1);

    repositories
        .controllers
        .claim_controller(&session_id, "client-1")
        .await
        .expect("认领 controller");
    repositories
        .events
        .append_event(&session_id, EventKind::TurnStarted, json!({}))
        .await
        .expect("TurnStarted");
    repositories
        .events
        .append_event(
            &session_id,
            EventKind::ToolCallStarted,
            json!({"tool_name": "read_file"}),
        )
        .await
        .expect("ToolCallStarted");
    repositories
        .events
        .append_event(
            &session_id,
            EventKind::ToolCallCompleted,
            json!({"tool_name": "read_file", "status": "ok"}),
        )
        .await
        .expect("ToolCallCompleted");
    repositories
        .events
        .append_event(
            &session_id,
            EventKind::ToolCallCompleted,
            json!({"tool_name": "read_file", "status": "error"}),
        )
        .await
        .expect("ToolCallCompleted(error)");
    repositories
        .events
        .append_event(&session_id, EventKind::AssistantMessage, json!({}))
        .await
        .expect("AssistantMessage");
    repositories
        .events
        .append_event(&session_id, EventKind::TurnCompleted, json!({}))
        .await
        .expect("TurnCompleted");

    let record = repositories
        .session_summaries
        .get(&session_id)
        .await
        .expect("读取摘要")
        .expect("摘要存在");
    let summary = &record.summary;
    assert_eq!(summary.title, "test");
    assert_eq!(summary.controller_client_id.as_deref(), Some("client-1"));
    assert_eq!(summary.controller_lease_epoch, 1);
    assert_eq!(summary.last_event_seq, 8);
    assert_eq!(summary.turns_started, 1);
    assert_eq!(summary.turns_completed, 1);
    assert_eq!(summary.assistant_messages, 1);
    assert_eq!(summary.tool_calls_started, 1);
    assert_eq!(summary.tool_calls_completed, 2);
    assert_eq!(summary.tool_calls_failed, 1);

    let rebuilt = repositories
        .session_summary_projection
        .rebuild_session(&session_id)
        .await
        .expect("重建摘要")
        .expect("会话存在");
    assert_eq!(&rebuilt, summary, "增量折叠与全量重放必须逐字段一致");
}

#[tokio::test]
async fn rebuild_repairs_deleted_and_corrupted_checkpoints() {
    let root = temp_root("oc-proj-rebuild");
    let (repositories, session_id) = setup_session(&root).await;
    repositories
        .events
        .append_event(&session_id, EventKind::TurnStarted, json!({}))
        .await
        .expect("TurnStarted");
    repositories
        .events
        .append_event(&session_id, EventKind::TurnCompleted, json!({}))
        .await
        .expect("TurnCompleted");
    let expected = repositories
        .session_summaries
        .get(&session_id)
        .await
        .expect("读取摘要")
        .expect("摘要存在")
        .summary;

    assert!(
        repositories
            .session_summaries
            .delete(&session_id)
            .await
            .expect("删除摘要")
    );
    let rebuilt = repositories
        .session_summary_projection
        .rebuild_session(&session_id)
        .await
        .expect("重建摘要")
        .expect("会话存在");
    assert_eq!(rebuilt, expected);

    let mut corrupted = expected.clone();
    corrupted.turns_started = 99;
    corrupted.last_event_seq = 1;
    repositories
        .session_summaries
        .save(SessionSummaryRecord {
            schema_version: SESSION_SUMMARY_SCHEMA_VERSION,
            summary: corrupted,
        })
        .await
        .expect("写入损坏摘要");
    let repaired = repositories
        .session_summary_projection
        .rebuild_session(&session_id)
        .await
        .expect("修复摘要")
        .expect("会话存在");
    assert_eq!(repaired, expected);
}

#[tokio::test]
async fn stale_schema_version_checkpoint_is_rebuilt_on_next_event_and_read() {
    let root = temp_root("oc-proj-version");
    let (repositories, session_id) = setup_session(&root).await;
    let mut bogus = repositories
        .session_summaries
        .get(&session_id)
        .await
        .expect("读取摘要")
        .expect("摘要存在")
        .summary;
    bogus.turns_started = 7;
    repositories
        .session_summaries
        .save(SessionSummaryRecord {
            schema_version: SESSION_SUMMARY_SCHEMA_VERSION - 1,
            summary: bogus,
        })
        .await
        .expect("写入旧版本检查点");

    repositories
        .events
        .append_event(&session_id, EventKind::TurnStarted, json!({}))
        .await
        .expect("TurnStarted");
    let healed = repositories
        .session_summaries
        .get(&session_id)
        .await
        .expect("读取摘要")
        .expect("摘要存在");
    assert_eq!(healed.schema_version, SESSION_SUMMARY_SCHEMA_VERSION);
    assert_eq!(healed.summary.turns_started, 1);
    assert_eq!(healed.summary.last_event_seq, 2);

    repositories
        .session_summaries
        .save(SessionSummaryRecord {
            schema_version: SESSION_SUMMARY_SCHEMA_VERSION - 1,
            summary: healed.summary.clone(),
        })
        .await
        .expect("再次写入旧版本检查点");
    let service = CoreService::new(
        repositories.clone(),
        TEST_AUTH_TOKEN.to_owned(),
        "0.1.0".to_owned(),
    )
    .expect("构建服务");
    let summary = service
        .session_summary(&session_id)
        .await
        .expect("读取摘要")
        .expect("会话存在");
    assert_eq!(summary, healed.summary);
}

#[tokio::test]
async fn rebuild_all_reports_sessions_and_events() {
    let root = temp_root("oc-proj-all");
    let (repositories, first) = setup_session(&root).await;
    let project = repositories
        .sessions
        .get_session(&first)
        .await
        .expect("读取会话")
        .expect("会话存在")
        .project_id;
    let second = repositories
        .sessions
        .create_session(oc_protocol::CreateSessionParams {
            project_id: project,
            title: "second".to_owned(),
            mode: None,
            agent_profile: None,
            cwd: None,
            additional_dirs: Vec::new(),
            worktree: None,
        })
        .await
        .expect("创建第二个会话")
        .id;
    repositories
        .events
        .append_event(&second, EventKind::TurnStarted, json!({}))
        .await
        .expect("第二个会话事件");
    repositories
        .session_summaries
        .delete(&first)
        .await
        .expect("删除第一个摘要");
    repositories
        .session_summaries
        .delete(&second)
        .await
        .expect("删除第二个摘要");

    let report = repositories
        .session_summary_projection
        .rebuild_all()
        .await
        .expect("全量重建");
    assert_eq!(report.sessions, 2);
    assert_eq!(report.events, 3);
    let restored = repositories
        .session_summaries
        .list()
        .await
        .expect("列出摘要");
    assert_eq!(restored.len(), 2);
}

#[tokio::test]
async fn projection_apply_is_idempotent_and_rejects_sequence_gap() {
    let root = temp_root("oc-proj-apply");
    let (repositories, session_id) = setup_session(&root).await;
    let first = Event {
        seq: 1,
        session_id: session_id.clone(),
        kind: EventKind::SessionCreated,
        payload: json!({"title": "test", "cwd": "/w"}),
        created_at_ms: 1,
    };
    repositories
        .session_summary_projection
        .apply(&first)
        .await
        .expect("重复应用首条事件应幂等");
    let summary = repositories
        .session_summaries
        .get(&session_id)
        .await
        .expect("读取摘要")
        .expect("摘要存在")
        .summary;
    assert_eq!(summary.last_event_seq, 1);
    assert_eq!(summary.turns_started, 0);

    let gap = Event {
        seq: 5,
        session_id,
        kind: EventKind::TurnStarted,
        payload: json!({}),
        created_at_ms: 2,
    };
    let error = repositories
        .session_summary_projection
        .apply(&gap)
        .await
        .expect_err("跳号事件必须报错");
    assert!(matches!(
        error,
        StoreError::ProjectionSequence {
            expected: 2,
            found: 5
        }
    ));
}

#[tokio::test]
async fn session_summary_rpc_returns_projection_and_rejects_unknown_session() {
    let root = temp_root("oc-proj-rpc");
    let (repositories, session_id) = setup_session(&root).await;
    repositories
        .events
        .append_event(&session_id, EventKind::TurnStarted, json!({}))
        .await
        .expect("TurnStarted");
    let service = CoreService::new(
        repositories.clone(),
        TEST_AUTH_TOKEN.to_owned(),
        "0.1.0".to_owned(),
    )
    .expect("构建服务");
    let mut state = initialized_state(&service).await;

    let response = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(2),
                methods::SESSION_SUMMARY,
                &SessionIdParams {
                    session_id: session_id.clone(),
                },
            )
            .expect("构造请求"),
        )
        .await;
    assert!(response.error.is_none(), "session.summary 应成功");
    let result: SessionSummaryResult =
        serde_json::from_value(response.result.expect("结果载荷")).expect("解析摘要结果");
    assert_eq!(result.summary.session_id, session_id);
    assert_eq!(result.summary.turns_started, 1);
    assert_eq!(result.summary.last_event_seq, 2);

    let missing = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(3),
                methods::SESSION_SUMMARY,
                &SessionIdParams {
                    session_id: "missing-session".to_owned(),
                },
            )
            .expect("构造请求"),
        )
        .await;
    assert_eq!(
        missing.error.expect("未知会话应报错").code,
        JsonRpcErrorCode::NOT_FOUND
    );
}

#[tokio::test]
async fn agent_loop_turn_updates_session_summary_atomically() {
    let root = temp_root("oc-proj-driver");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![final_response("完成")]));
    let driver = driver(&repositories, Arc::clone(&provider));
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "你好".to_owned(), rx)
        .await
        .expect("turn 应完成");

    let summary = repositories
        .session_summaries
        .get(&session_id)
        .await
        .expect("读取摘要")
        .expect("摘要存在")
        .summary;
    let events = repositories
        .events
        .list_events(&session_id, 0, 100)
        .await
        .expect("读取事件");
    assert_eq!(summary.last_event_seq, events.events.len() as u64);
    assert_eq!(summary.turns_started, 1);
    assert_eq!(summary.turns_completed, 1);
    assert_eq!(summary.assistant_messages, 1);

    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息");
    assert_eq!(messages.len(), 2, "用户消息与助手消息");
    let rebuilt = repositories
        .session_summary_projection
        .rebuild_session(&session_id)
        .await
        .expect("重建摘要")
        .expect("会话存在");
    assert_eq!(rebuilt, summary);
}

#[tokio::test]
async fn failed_turn_rolls_back_message_and_event_together_on_persistence_failure() {
    let root = temp_root("oc-proj-rollback");
    let (repositories, session_id) = setup_session(&root).await;
    let result: Result<(), StoreError> = oc_core::domain::repositories::with_unit_of_work(
        &*repositories.unit_of_work,
        async |tx| -> Result<(), StoreError> {
            tx.messages
                .append_message(MessageDraft::text(
                    &session_id,
                    MessageRole::Assistant,
                    "partial",
                ))
                .await?;
            tx.events
                .append_event(&session_id, EventKind::AssistantMessage, json!({}))
                .await?;
            Err(StoreError::InvalidData("模拟持久化失败".to_owned()))
        },
    )
    .await;
    assert!(result.is_err());
    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息");
    assert!(messages.is_empty());
    let summary = repositories
        .session_summaries
        .get(&session_id)
        .await
        .expect("读取摘要")
        .expect("摘要存在")
        .summary;
    assert_eq!(summary.assistant_messages, 0);
    assert_eq!(summary.last_event_seq, 1);
}
