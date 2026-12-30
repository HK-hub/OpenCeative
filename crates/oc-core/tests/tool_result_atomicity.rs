//! 工具结果原子性测试：工具结果消息、`ToolCallCompleted` 事件与快照必须同事务提交/回滚。

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::goal_support::build_harness;
use common::harness_support::{final_response, tool_response};
use common::{setup_session, temp_root};
use oc_core::StoreError;
use oc_core::domain::repositories::{
    CommitReceipt, RepoFuture, Repositories, UnitOfWork, UnitOfWorkFactory,
};
use oc_core::harness::{HarnessSettings, MockProvider, StateMachineAgentLoop};
use oc_protocol::{EventKind, tools};

struct FailingCommitFactory {
    inner: Arc<dyn UnitOfWorkFactory>,
    fail_at: usize,
    started: AtomicUsize,
}

impl FailingCommitFactory {
    fn new(inner: Arc<dyn UnitOfWorkFactory>, fail_at: usize) -> Self {
        Self {
            inner,
            fail_at,
            started: AtomicUsize::new(0),
        }
    }
}

impl UnitOfWorkFactory for FailingCommitFactory {
    fn begin(&self) -> RepoFuture<'_, Result<Box<dyn UnitOfWork>, StoreError>> {
        let inner = Arc::clone(&self.inner);
        let call = self.started.fetch_add(1, Ordering::SeqCst) + 1;
        let fail = call == self.fail_at;
        Box::pin(async move {
            let unit = inner.begin().await?;
            Ok(Box::new(FailingUnit { inner: unit, fail }) as Box<dyn UnitOfWork>)
        })
    }
}

struct FailingUnit {
    inner: Box<dyn UnitOfWork>,
    fail: bool,
}

impl UnitOfWork for FailingUnit {
    fn repositories(&self) -> &Repositories {
        self.inner.repositories()
    }

    fn commit(self: Box<Self>) -> RepoFuture<'static, Result<CommitReceipt, StoreError>> {
        let Self { inner, fail } = *self;
        Box::pin(async move {
            if fail {
                let _ = inner.rollback().await;
                return Err(StoreError::Unavailable("注入提交失败".to_owned()));
            }
            inner.commit().await
        })
    }

    fn rollback(self: Box<Self>) -> RepoFuture<'static, Result<(), StoreError>> {
        self.inner.rollback()
    }
}

#[tokio::test]
async fn tool_result_message_and_completed_event_roll_back_together() {
    let root = temp_root("oc-tool-result-atomicity");
    let (repositories, session_id) = setup_session(&root).await;
    let factory: Arc<dyn UnitOfWorkFactory> = Arc::new(FailingCommitFactory::new(
        repositories.unit_of_work.clone(),
        2,
    ));
    let mut failing_repositories = repositories.clone();
    failing_repositories.unit_of_work = factory;
    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call-todo",
            tools::TODO_WRITE,
            r#"{"items":[{"content":"任务","status":"pending"}]}"#,
        ),
        final_response("不应到达"),
    ]));
    let harness = build_harness(
        &failing_repositories,
        Arc::clone(&provider),
        HarnessSettings::default(),
    );
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let error = driver
        .run_turn(&session_id, "开始".to_owned(), rx)
        .await
        .expect_err("工具结果提交失败应终止 turn");
    assert_eq!(error.failure_code(), "store_error");

    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("消息");
    assert_eq!(
        messages.len(),
        2,
        "仅保留用户消息与带工具调用的助手消息，工具结果必须回滚"
    );
    let events = repositories
        .events
        .list_events(&session_id, 0, 100)
        .await
        .expect("事件")
        .events;
    assert!(
        !events
            .iter()
            .any(|event| event.kind == EventKind::ToolCallCompleted),
        "ToolCallCompleted 必须与工具结果同事务回滚"
    );
    assert!(
        events
            .iter()
            .any(|event| event.kind == EventKind::TurnFailed)
    );
}
