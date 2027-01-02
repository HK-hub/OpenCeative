//! 并发与压力回归：多会话并发、单会话竞争、取消风暴与长事件流分页。

mod common;

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use common::{TEST_AUTH_TOKEN, initialized_state, temp_root};
use oc_core::harness::{
    AgentLoopDeps, AutoApprovalGateway, CancelToken, ChatProvider, ChatRequest, ChatResponse,
    HarnessError, HarnessSettings, HookRegistry, InMemoryToolRegistry, MockProvider, ProviderError,
    ProviderFuture, ProviderStream, RulePolicyEvaluator, StateMachineAgentLoop, TurnRegistry,
    default_code_rules,
};
use oc_core::{CoreService, MAX_EVENT_PAGE_LIMIT, Repositories, SqliteDatabase};
use oc_protocol::{
    ApprovalDecision, CreateSessionParams, Event, EventKind, ListEventsParams, ListEventsResult,
    MessageRole, RequestId, RpcRequest, TurnResultStatus, methods,
};

const SESSION_COUNT: usize = 8;
const CANCEL_SESSION_COUNT: usize = 12;
const REGISTRY_ATTEMPTS: usize = 16;
const EVENT_TOTAL: usize = 1_500;
const EVENT_PAGE_SIZE: u32 = 100;
const GUARD_TIMEOUT_SECS: u64 = 5;

fn assert_contiguous_seq(events: &[Event]) {
    for (index, event) in events.iter().enumerate() {
        let expected = u64::try_from(index).unwrap_or(u64::MAX) + 1;
        assert_eq!(event.seq, expected, "事件序号不连续：{:?}", event.kind);
    }
}

fn final_response(content: &str) -> ChatResponse {
    ChatResponse {
        content: Some(content.to_owned()),
        finish_reason: Some("stop".to_owned()),
        ..ChatResponse::default()
    }
}

fn test_settings() -> HarnessSettings {
    let mut settings = HarnessSettings::default();
    settings.skills.enabled = false;
    settings
}

fn build_driver(
    repositories: &Repositories,
    provider: Arc<dyn ChatProvider>,
) -> StateMachineAgentLoop {
    StateMachineAgentLoop::new(AgentLoopDeps {
        repositories: repositories.clone(),
        provider,
        tools: Arc::new(InMemoryToolRegistry::builtin_code()),
        policy: Arc::new(RulePolicyEvaluator::new(default_code_rules())),
        approvals: Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
        settings: Arc::new(test_settings()),
        hooks: Arc::new(HookRegistry::empty()),
    })
}

async fn create_sessions(count: usize, prefix: &str) -> (Repositories, Vec<String>) {
    let root = temp_root(prefix);
    let project_dir = root.join("project");
    std::fs::create_dir_all(&project_dir).expect("创建项目目录");
    let database = SqliteDatabase::open(root.join("core.db"))
        .await
        .expect("打开数据库");
    let repositories = database.repositories();
    let project_id = register_project(&repositories, &project_dir).await;
    let mut sessions = Vec::with_capacity(count);
    for index in 0..count {
        let session = repositories
            .sessions
            .create_session(CreateSessionParams {
                project_id: project_id.clone(),
                title: format!("session-{index}"),
                mode: None,
                agent_profile: None,
                cwd: None,
                additional_dirs: Vec::new(),
                worktree: None,
            })
            .await
            .expect("创建会话");
        sessions.push(session.id);
    }
    (repositories, sessions)
}

async fn register_project(repositories: &Repositories, project_dir: &Path) -> String {
    repositories
        .projects
        .add_project(
            project_dir.to_string_lossy().into_owned(),
            "concurrency".to_owned(),
        )
        .await
        .expect("注册项目")
        .id
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_turns_across_sessions_complete_with_isolated_streams() {
    let (repositories, sessions) = create_sessions(SESSION_COUNT, "oc-concurrency-sessions").await;
    let responses = (0..SESSION_COUNT)
        .map(|index| final_response(&format!("回复-{index}")))
        .collect();
    let provider: Arc<dyn ChatProvider> = Arc::new(MockProvider::new(responses));
    let driver = build_driver(&repositories, provider);
    let barrier = Arc::new(tokio::sync::Barrier::new(SESSION_COUNT));
    let mut tasks = Vec::with_capacity(SESSION_COUNT);
    for session_id in &sessions {
        let driver = driver.clone();
        let barrier = Arc::clone(&barrier);
        let session_id = session_id.clone();
        tasks.push(tokio::spawn(async move {
            barrier.wait().await;
            let (_tx, cancel) = tokio::sync::watch::channel(false);
            let result = driver
                .run_turn(&session_id, "并发测试".to_owned(), cancel)
                .await;
            (session_id, result)
        }));
    }
    let mut assistant_texts = BTreeSet::new();
    for task in tasks {
        let (session_id, result) = task.await.expect("任务不应 panic");
        let outcome = result.expect("并发 turn 应完成");
        assert_eq!(outcome.status, TurnResultStatus::Completed);
        let events = repositories
            .events
            .list_events(&session_id, 0, 100)
            .await
            .expect("读取事件")
            .events;
        assert_contiguous_seq(&events);
        assert!(
            events.iter().all(|event| event.session_id == session_id),
            "事件不得跨会话串扰"
        );
        assert_eq!(
            events
                .iter()
                .filter(|event| event.kind == EventKind::TurnCompleted)
                .count(),
            1
        );
        let messages = repositories
            .messages
            .list_messages(&session_id)
            .await
            .expect("读取消息");
        let assistant: Vec<_> = messages
            .iter()
            .filter(|message| message.role == MessageRole::Assistant)
            .collect();
        assert_eq!(assistant.len(), 1, "每会话恰一条助手消息");
        assert!(assistant_texts.insert(assistant[0].content.clone()));
        let ledger = repositories
            .model_calls
            .list_by_session(&session_id)
            .await
            .expect("读取账本");
        assert_eq!(ledger.len(), 1, "每会话恰一条模型账本");
    }
    assert_eq!(assistant_texts.len(), SESSION_COUNT, "响应不应跨会话串扰");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_turn_registry_start_allows_single_active_turn() {
    let registry = Arc::new(TurnRegistry::new());
    let barrier = Arc::new(tokio::sync::Barrier::new(REGISTRY_ATTEMPTS));
    let mut tasks = Vec::with_capacity(REGISTRY_ATTEMPTS);
    for _ in 0..REGISTRY_ATTEMPTS {
        let registry = Arc::clone(&registry);
        let barrier = Arc::clone(&barrier);
        tasks.push(tokio::spawn(async move {
            barrier.wait().await;
            registry.try_start("session-race")
        }));
    }
    let mut winners = Vec::new();
    let mut conflicts = 0usize;
    for task in tasks {
        match task.await.expect("任务不应 panic") {
            Ok((_receiver, guard)) => winners.push(guard),
            Err(HarnessError::ActiveTurnExists) => conflicts += 1,
            Err(other) => panic!("非预期错误：{other}"),
        }
    }
    assert_eq!(winners.len(), 1, "同一会话只允许一个 active turn");
    assert_eq!(conflicts, REGISTRY_ATTEMPTS - 1);
    assert!(registry.cancel("session-race"), "应能取消活动 turn");
    drop(winners);
    let (_receiver, guard) = registry
        .try_start("session-race")
        .expect("空闲后应可再次启动");
    drop(guard);
    assert!(!registry.cancel("session-race"), "守卫释放后应无活动 turn");
}

struct HangingProvider {
    arrived: tokio::sync::watch::Sender<usize>,
}

impl ChatProvider for HangingProvider {
    fn stream(
        &self,
        _request: ChatRequest,
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<ProviderStream, ProviderError>> {
        Box::pin(async move {
            self.arrived
                .send_modify(|count| *count = count.saturating_add(1));
            let already_cancelled = *cancel.borrow();
            let mut cancel = cancel;
            if !already_cancelled {
                let _ = cancel.wait_for(|cancelled| *cancelled).await;
            }
            Err(ProviderError::Cancelled)
        })
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancel_storm_marks_all_sessions_cancelled_without_partial_messages() {
    let (repositories, sessions) = create_sessions(CANCEL_SESSION_COUNT, "oc-cancel-storm").await;
    let (arrived_tx, mut arrived_rx) = tokio::sync::watch::channel(0usize);
    let provider: Arc<dyn ChatProvider> = Arc::new(HangingProvider {
        arrived: arrived_tx,
    });
    let driver = build_driver(&repositories, provider);
    let mut senders = Vec::with_capacity(CANCEL_SESSION_COUNT);
    let mut tasks = Vec::with_capacity(CANCEL_SESSION_COUNT);
    for session_id in sessions.clone() {
        let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
        senders.push(cancel_tx);
        let driver = driver.clone();
        tasks.push(tokio::spawn(async move {
            let result = driver
                .run_turn(&session_id, "取消测试".to_owned(), cancel_rx)
                .await;
            (session_id, result)
        }));
    }
    tokio::time::timeout(
        Duration::from_secs(GUARD_TIMEOUT_SECS),
        arrived_rx.wait_for(|count| *count >= CANCEL_SESSION_COUNT),
    )
    .await
    .expect("等待所有会话到达模型挂起超时")
    .expect("到达计数的 watch 通道不应关闭");
    for sender in senders {
        sender.send(true).expect("发送取消信号");
    }
    for task in tasks {
        let (session_id, result) = task.await.expect("任务不应 panic");
        let outcome = result.expect("取消应返回结果");
        assert_eq!(outcome.status, TurnResultStatus::Cancelled);
        assert_eq!(outcome.final_response, "");
        let events = repositories
            .events
            .list_events(&session_id, 0, 100)
            .await
            .expect("读取事件")
            .events;
        assert_contiguous_seq(&events);
        assert_eq!(
            events
                .iter()
                .filter(|event| event.kind == EventKind::TurnCancelled)
                .count(),
            1
        );
        assert_eq!(
            events
                .iter()
                .filter(|event| event.kind == EventKind::AssistantMessage)
                .count(),
            0
        );
        let messages = repositories
            .messages
            .list_messages(&session_id)
            .await
            .expect("读取消息");
        assert!(
            messages
                .iter()
                .all(|message| message.role != MessageRole::Assistant),
            "取消不应写入助手消息"
        );
    }
    let incomplete = repositories
        .run_snapshots
        .list_incomplete()
        .await
        .expect("读取未完成快照");
    assert!(incomplete.is_empty(), "取消后不应存在未完成快照");
}

#[tokio::test]
async fn long_event_stream_paging_has_no_gaps_or_duplicates() {
    let root = temp_root("oc-event-paging");
    let project_dir = root.join("project");
    std::fs::create_dir_all(&project_dir).expect("创建项目目录");
    let database = SqliteDatabase::open(root.join("core.db"))
        .await
        .expect("打开数据库");
    let repositories = database.repositories();
    let project_id = register_project(&repositories, &project_dir).await;
    let session_id = repositories
        .sessions
        .create_session(CreateSessionParams {
            project_id,
            title: "event-paging".to_owned(),
            mode: None,
            agent_profile: None,
            cwd: None,
            additional_dirs: Vec::new(),
            worktree: None,
        })
        .await
        .expect("创建会话")
        .id;
    for index in 0..EVENT_TOTAL {
        repositories
            .events
            .append_event(
                &session_id,
                EventKind::AssistantMessage,
                serde_json::json!({"index": index}),
            )
            .await
            .expect("追加事件");
    }
    let mut expected_seq = 1u64;
    let mut after_seq = 0u64;
    let mut seen = 0usize;
    loop {
        let page = repositories
            .events
            .list_events(&session_id, after_seq, EVENT_PAGE_SIZE)
            .await
            .expect("分页读取");
        if page.events.is_empty() {
            break;
        }
        for event in &page.events {
            assert_eq!(event.seq, expected_seq, "事件序号必须连续且无重复");
            assert_eq!(event.session_id, session_id);
            expected_seq += 1;
            seen += 1;
        }
        assert_eq!(page.next_after_seq, expected_seq - 1);
        after_seq = page.next_after_seq;
    }
    assert_eq!(seen, EVENT_TOTAL + 1, "SessionCreated + 追加事件");

    let service = CoreService::new(repositories, TEST_AUTH_TOKEN.to_owned(), "0.1.0".to_owned())
        .expect("创建 Core 服务");
    let mut state = initialized_state(&service).await;
    let response = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(42),
                methods::EVENT_LIST,
                &ListEventsParams {
                    session_id: session_id.clone(),
                    after_seq: 0,
                    limit: Some(u32::MAX),
                },
            )
            .expect("构造 event.list 请求"),
        )
        .await;
    assert!(response.error.is_none(), "event.list 应成功");
    let page: ListEventsResult =
        serde_json::from_value(response.result.expect("结果存在")).expect("解析分页结果");
    assert_eq!(
        page.events.len(),
        MAX_EVENT_PAGE_LIMIT as usize,
        "limit 必须被钳制"
    );
    assert_eq!(page.events[0].seq, 1);
    assert_eq!(
        page.events.last().map(|event| event.seq),
        Some(u64::from(MAX_EVENT_PAGE_LIMIT))
    );
    assert_eq!(page.next_after_seq, u64::from(MAX_EVENT_PAGE_LIMIT));
}
