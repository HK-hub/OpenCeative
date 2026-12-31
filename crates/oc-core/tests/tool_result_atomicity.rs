//! 工具结果原子性测试：结果提交失败时回滚原始结果，并以合成结果补齐工具调用配对。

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
async fn failed_tool_result_commit_settles_with_unknown_outcome() {
    let root = temp_root("oc-tool-result-atomicity");
    let (repositories, session_id) = setup_session(&root).await;
    let factory: Arc<dyn UnitOfWorkFactory> = Arc::new(FailingCommitFactory::new(
        repositories.unit_of_work.clone(),
        3,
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
        3,
        "用户消息、助手工具调用与合成工具结果必须完整配对"
    );
    let assistant = messages
        .iter()
        .find(|message| !message.tool_calls.is_empty())
        .expect("助手工具调用应已提交");
    assert_eq!(assistant.tool_calls.len(), 1);
    let tool_message = messages
        .iter()
        .find(|message| message.tool_call_id.as_deref() == Some("call-todo"))
        .expect("应写入合成工具结果");
    assert!(
        tool_message.content.contains("结果未知"),
        "原始工具结果应回滚，仅保留合成结算结果"
    );
    let events = repositories
        .events
        .list_events(&session_id, 0, 100)
        .await
        .expect("事件")
        .events;
    let completed: Vec<_> = events
        .iter()
        .filter(|event| event.kind == EventKind::ToolCallCompleted)
        .collect();
    assert_eq!(completed.len(), 1, "原始完成事件必须回滚，仅保留合成事件");
    assert_eq!(completed[0].payload["status"], "outcome_unknown");
    assert!(
        events
            .iter()
            .any(|event| event.kind == EventKind::TurnFailed)
    );
}
