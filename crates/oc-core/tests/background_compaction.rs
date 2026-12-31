//! 后台异步压缩测试：摘要任务与主模型请求并发执行、回合结束汇合并记账与发事件。

mod common;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use common::{setup_session, temp_root};
use oc_core::domain::models::MessageDraft;
use oc_core::harness::{
    AutoApprovalGateway, CancelToken, ChatProvider, ChatRequest, Harness, HarnessSettings,
    ProviderError, ProviderEvent, ProviderFuture, ProviderStream, StateMachineAgentLoop,
};
use oc_protocol::{ApprovalDecision, EventKind, MessageRole, TurnResultStatus};
use tokio::sync::Notify;

const SUMMARY_MODEL: &str = "summary-model";
const MAIN_MODEL: &str = "main-model";
const STEP_TIMEOUT: Duration = Duration::from_secs(5);

struct ConcurrentCompactionProvider {
    summary_started: Arc<AtomicBool>,
    summary_signal: Arc<Notify>,
    main_entered: Arc<Notify>,
    release_summary: Arc<Notify>,
    requests: Mutex<Vec<ChatRequest>>,
}

impl ChatProvider for ConcurrentCompactionProvider {
    fn provider_name(&self) -> &str {
        "concurrent-compaction"
    }

    fn stream(
        &self,
        request: ChatRequest,
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<ProviderStream, ProviderError>> {
        let summary_started = Arc::clone(&self.summary_started);
        let summary_signal = Arc::clone(&self.summary_signal);
        let main_entered = Arc::clone(&self.main_entered);
        let release_summary = Arc::clone(&self.release_summary);
        Box::pin(async move {
            self.requests
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(request.clone());
            if request.model == SUMMARY_MODEL {
                summary_started.store(true, Ordering::SeqCst);
                summary_signal.notify_one();
                let mut cancel = cancel;
                tokio::select! {
                    _ = release_summary.notified() => {}
                    _ = cancel.changed() => return Err(ProviderError::Cancelled),
                }
                return Ok(text_stream("后台摘要"));
            }
            main_entered.notify_one();
            if !summary_started.load(Ordering::SeqCst)
                && tokio::time::timeout(STEP_TIMEOUT, summary_signal.notified())
                    .await
                    .is_err()
            {
                return Err(ProviderError::Protocol(
                    "主模型请求期间未启动后台压缩".to_owned(),
                ));
            }
            Ok(text_stream("主答复"))
        })
    }
}

fn text_stream(text: &str) -> ProviderStream {
    let events: Vec<Result<ProviderEvent, ProviderError>> = vec![
        Ok(ProviderEvent::ResponseStarted {
            model: "test".to_owned(),
        }),
        Ok(ProviderEvent::TextDelta {
            delta: text.to_owned(),
        }),
        Ok(ProviderEvent::ResponseCompleted {
            finish_reason: Some("stop".to_owned()),
        }),
    ];
    Box::pin(futures_util::stream::iter(events))
}

async fn seed_long_history(repositories: &oc_core::Repositories, session_id: &str) {
    let long_old = "旧".repeat(200);
    for (role, content) in [
        (MessageRole::User, format!("旧问题：{long_old}")),
        (MessageRole::Assistant, format!("旧回答：{long_old}")),
        (MessageRole::User, "保留消息".to_owned()),
        (MessageRole::Assistant, "保留回答".to_owned()),
    ] {
        repositories
            .messages
            .append_message(MessageDraft::text(session_id, role, content))
            .await
            .expect("写入历史消息");
    }
}

#[tokio::test]
async fn background_compaction_runs_with_model_request_and_absorbs_at_turn_end() {
    let root = temp_root("oc-background-compaction");
    let (repositories, session_id) = setup_session(&root).await;
    seed_long_history(&repositories, &session_id).await;
    let summary_started = Arc::new(AtomicBool::new(false));
    let summary_signal = Arc::new(Notify::new());
    let main_entered = Arc::new(Notify::new());
    let release_summary = Arc::new(Notify::new());
    let provider = Arc::new(ConcurrentCompactionProvider {
        summary_started: Arc::clone(&summary_started),
        summary_signal: Arc::clone(&summary_signal),
        main_entered: Arc::clone(&main_entered),
        release_summary: Arc::clone(&release_summary),
        requests: Mutex::new(Vec::new()),
    });
    let settings = HarnessSettings {
        default_model: MAIN_MODEL.to_owned(),
        auto_compact: true,
        background_compaction: true,
        context_window_tokens: 1_000,
        reserve_tokens: 100,
        keep_recent_tokens: 20,
        max_compaction_input_chars: 8_000,
        compaction_model: Some(SUMMARY_MODEL.to_owned()),
        ..HarnessSettings::default()
    };
    let harness = Harness::new(
        &repositories,
        provider as Arc<dyn ChatProvider>,
        settings,
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, cancel) = tokio::sync::watch::channel(false);
    let session = session_id.clone();
    let task =
        tokio::spawn(async move { driver.run_turn(&session, "继续".to_owned(), cancel).await });
    tokio::time::timeout(STEP_TIMEOUT, main_entered.notified())
        .await
        .expect("主模型请求应已进入");
    tokio::time::timeout(STEP_TIMEOUT, async {
        while !summary_started.load(Ordering::SeqCst) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("后台压缩必须在主模型请求期间并行启动");
    release_summary.notify_one();
    let result = tokio::time::timeout(STEP_TIMEOUT, task)
        .await
        .expect("回合应在超时内完成")
        .expect("任务可 join")
        .expect("回合成功");
    assert_eq!(result.status, TurnResultStatus::Completed);
    assert_eq!(result.final_response, "主答复");

    let compaction = repositories
        .compactions
        .latest_compaction(&session_id)
        .await
        .expect("读取压缩记录")
        .expect("回合结束应汇合并持久化后台压缩");
    assert!(
        compaction.summary.contains("后台摘要"),
        "{}",
        compaction.summary
    );
    let events = repositories
        .events
        .list_events(&session_id, 0, 200)
        .await
        .expect("读取事件")
        .events;
    assert!(
        events
            .iter()
            .any(|event| event.kind == EventKind::ContextCompacted),
        "应写入 ContextCompacted 事件"
    );
    let ledger = repositories
        .model_calls
        .list_by_session(&session_id)
        .await
        .expect("读取账单");
    assert_eq!(ledger.len(), 2, "主请求与后台摘要各记一条账单");
}
