//! 流式工具执行测试：并发安全只读工具在模型流中推测执行、重试丢弃与配置门控。

mod common;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use common::{setup_session, temp_root};
use oc_core::harness::{
    AutoApprovalGateway, CancelToken, ChatProvider, ChatRequest, EventListener, Harness,
    HarnessSettings, HookContext, HookEvent, HookFuture, HookOutcome, ProviderError, ProviderEvent,
    ProviderFuture, ProviderStream, ProviderToolCall, StateMachineAgentLoop, Tool,
    ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput,
};
use oc_protocol::{ApprovalDecision, ApprovalRisk, EventKind, TurnResultStatus, tools};
use serde_json::{Value, json};
use tokio::sync::Notify;

const STREAM_WAIT_TIMEOUT: Duration = Duration::from_millis(400);
const TURN_TIMEOUT: Duration = Duration::from_secs(5);

enum ScriptStep {
    Emit(ProviderEvent),
    WaitThen {
        notify: Arc<Notify>,
        observed: Arc<AtomicBool>,
        event: ProviderEvent,
    },
}

struct ScriptProvider {
    scripts: Mutex<VecDeque<Vec<ScriptStep>>>,
    requests: Mutex<Vec<ChatRequest>>,
}

impl ScriptProvider {
    fn new(scripts: Vec<Vec<ScriptStep>>) -> Self {
        Self {
            scripts: Mutex::new(scripts.into()),
            requests: Mutex::new(Vec::new()),
        }
    }

    fn request_count(&self) -> usize {
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }
}

impl ChatProvider for ScriptProvider {
    fn provider_name(&self) -> &str {
        "script"
    }

    fn stream(
        &self,
        request: ChatRequest,
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<ProviderStream, ProviderError>> {
        Box::pin(async move {
            self.requests
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(request);
            if *cancel.borrow() {
                return Err(ProviderError::Cancelled);
            }
            let script = self
                .scripts
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .pop_front()
                .ok_or_else(|| ProviderError::Protocol("ScriptProvider 脚本已耗尽".to_owned()))?;
            let script: VecDeque<ScriptStep> = script.into();
            let stream = futures_util::stream::unfold(script, |mut steps| async move {
                let step = steps.pop_front()?;
                let event = match step {
                    ScriptStep::Emit(event) => event,
                    ScriptStep::WaitThen {
                        notify,
                        observed,
                        event,
                    } => {
                        if tokio::time::timeout(STREAM_WAIT_TIMEOUT, notify.notified())
                            .await
                            .is_ok()
                        {
                            observed.store(true, Ordering::SeqCst);
                        }
                        event
                    }
                };
                Some((Ok(event), steps))
            });
            Ok(Box::pin(stream) as ProviderStream)
        })
    }
}

fn tool_call(index: usize, id: &str, name: &str, arguments: &str) -> Vec<ScriptStep> {
    vec![
        ScriptStep::Emit(ProviderEvent::ResponseStarted {
            model: "test-model".to_owned(),
        }),
        ScriptStep::Emit(ProviderEvent::ToolCallStarted {
            index,
            id: id.to_owned(),
            name: name.to_owned(),
        }),
        ScriptStep::Emit(ProviderEvent::ToolCallDelta {
            index,
            arguments_delta: arguments.to_owned(),
        }),
        ScriptStep::Emit(ProviderEvent::ToolCallCompleted {
            index,
            call: ProviderToolCall {
                id: id.to_owned(),
                name: name.to_owned(),
                arguments: arguments.to_owned(),
            },
        }),
    ]
}

fn completed(reason: &str) -> ScriptStep {
    ScriptStep::Emit(ProviderEvent::ResponseCompleted {
        finish_reason: Some(reason.to_owned()),
    })
}

fn text_script(text: &str) -> Vec<ScriptStep> {
    vec![
        ScriptStep::Emit(ProviderEvent::ResponseStarted {
            model: "test-model".to_owned(),
        }),
        ScriptStep::Emit(ProviderEvent::TextDelta {
            delta: text.to_owned(),
        }),
        completed("stop"),
    ]
}

struct SignalingTool {
    name: &'static str,
    mutating: bool,
    executed: Arc<Notify>,
    count: Arc<AtomicUsize>,
}

impl Tool for SignalingTool {
    fn name(&self) -> &str {
        self.name
    }

    fn description(&self) -> &str {
        "测试用信号工具"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {"type": "string"},
                "content": {"type": "string"}
            },
            "required": ["path"]
        })
    }

    fn risk(&self) -> ApprovalRisk {
        if self.mutating {
            ApprovalRisk::Medium
        } else {
            ApprovalRisk::Low
        }
    }

    fn capabilities(&self) -> ToolCapabilities {
        ToolCapabilities {
            read_only: !self.mutating,
            mutating: self.mutating,
            network: false,
            process: false,
        }
    }

    fn execute<'a>(
        &'a self,
        _context: &'a ToolContext,
        _arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            self.count.fetch_add(1, Ordering::SeqCst);
            self.executed.notify_one();
            Ok(ToolOutput::success("signaled-output"))
        })
    }
}

struct RetryOnceHook {
    seen: AtomicBool,
}

impl EventListener for RetryOnceHook {
    fn name(&self) -> &str {
        "retry-finish-once"
    }

    fn on_event<'a>(&'a self, context: &'a HookContext) -> HookFuture<'a, HookOutcome> {
        let outcome = if context.event() == HookEvent::RequestFinish
            && !self.seen.swap(true, Ordering::SeqCst)
        {
            HookOutcome::retry("首次响应重试")
        } else {
            HookOutcome::continue_()
        };
        Box::pin(async move { outcome })
    }
}

fn driver_with_tool(
    repositories: &oc_core::Repositories,
    provider: Arc<ScriptProvider>,
    settings: HarnessSettings,
    tool: Arc<dyn Tool>,
    retry_on_finish: bool,
) -> StateMachineAgentLoop {
    let harness = Harness::new(
        repositories,
        provider as Arc<dyn ChatProvider>,
        settings,
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    harness.tools.register(tool);
    if retry_on_finish {
        harness.hooks.register(Arc::new(RetryOnceHook {
            seen: AtomicBool::new(false),
        }));
    }
    StateMachineAgentLoop::from_harness(&harness)
}

async fn run_turn(
    driver: &StateMachineAgentLoop,
    session_id: &str,
) -> oc_protocol::TurnStartResult {
    let (_tx, rx) = tokio::sync::watch::channel(false);
    tokio::time::timeout(
        TURN_TIMEOUT,
        driver.run_turn(session_id, "执行".to_owned(), rx),
    )
    .await
    .expect("turn 超时（可能出现流式执行死锁）")
    .expect("turn 完成")
}

fn script_with_wait(
    index: usize,
    id: &str,
    name: &str,
    arguments: &str,
    notify: Arc<Notify>,
    observed: Arc<AtomicBool>,
) -> Vec<ScriptStep> {
    let mut steps = tool_call(index, id, name, arguments);
    steps.push(ScriptStep::WaitThen {
        notify,
        observed,
        event: ProviderEvent::ResponseCompleted {
            finish_reason: Some("tool_calls".to_owned()),
        },
    });
    steps
}

#[tokio::test]
async fn read_only_tool_runs_during_stream_and_commits_once() {
    let root = temp_root("oc-stream-tool-run");
    let (repositories, session_id) = setup_session(&root).await;
    let executed = Arc::new(Notify::new());
    let count = Arc::new(AtomicUsize::new(0));
    let observed = Arc::new(AtomicBool::new(false));
    let provider = Arc::new(ScriptProvider::new(vec![
        script_with_wait(
            0,
            "call_1",
            tools::READ_FILE,
            r#"{"path":"a.txt"}"#,
            Arc::clone(&executed),
            Arc::clone(&observed),
        ),
        text_script("完成"),
    ]));
    let driver = driver_with_tool(
        &repositories,
        Arc::clone(&provider),
        HarnessSettings::default(),
        Arc::new(SignalingTool {
            name: tools::READ_FILE,
            mutating: false,
            executed: Arc::clone(&executed),
            count: Arc::clone(&count),
        }),
        false,
    );
    let result = run_turn(&driver, &session_id).await;
    assert_eq!(result.status, TurnResultStatus::Completed);
    assert!(
        observed.load(Ordering::SeqCst),
        "只读工具应在模型流结束前推测执行"
    );
    assert_eq!(
        count.load(Ordering::SeqCst),
        1,
        "推测结果应被复用，不得重复执行"
    );
    let events = repositories
        .events
        .list_events(&session_id, 0, 200)
        .await
        .expect("事件列表")
        .events;
    let started: Vec<usize> = events
        .iter()
        .enumerate()
        .filter(|(_, event)| event.kind == EventKind::ToolCallStarted)
        .map(|(index, _)| index)
        .collect();
    let completed: Vec<usize> = events
        .iter()
        .enumerate()
        .filter(|(_, event)| event.kind == EventKind::ToolCallCompleted)
        .map(|(index, _)| index)
        .collect();
    assert_eq!(started.len(), 1, "只提交一次 ToolCallStarted");
    assert_eq!(completed.len(), 1, "只提交一次 ToolCallCompleted");
    assert!(started[0] < completed[0], "工具事件顺序必须保持");
    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("消息列表");
    assert!(
        messages
            .iter()
            .any(|message| message.role == oc_protocol::MessageRole::Tool
                && message.content == "signaled-output"),
        "工具结果应按正常路径落库"
    );
}

#[tokio::test]
async fn request_finish_retry_discards_speculative_results_and_reexecutes() {
    let root = temp_root("oc-stream-tool-retry");
    let (repositories, session_id) = setup_session(&root).await;
    let executed = Arc::new(Notify::new());
    let count = Arc::new(AtomicUsize::new(0));
    let observed = Arc::new(AtomicBool::new(false));
    let first = script_with_wait(
        0,
        "call_1",
        tools::READ_FILE,
        r#"{"path":"a.txt"}"#,
        Arc::clone(&executed),
        Arc::new(AtomicBool::new(false)),
    );
    let second = script_with_wait(
        0,
        "call_1",
        tools::READ_FILE,
        r#"{"path":"a.txt"}"#,
        Arc::clone(&executed),
        Arc::clone(&observed),
    );
    let provider = Arc::new(ScriptProvider::new(vec![
        first,
        second,
        text_script("最终答复"),
    ]));
    let driver = driver_with_tool(
        &repositories,
        Arc::clone(&provider),
        HarnessSettings::default(),
        Arc::new(SignalingTool {
            name: tools::READ_FILE,
            mutating: false,
            executed: Arc::clone(&executed),
            count: Arc::clone(&count),
        }),
        true,
    );
    let result = run_turn(&driver, &session_id).await;
    assert_eq!(result.status, TurnResultStatus::Completed);
    assert!(observed.load(Ordering::SeqCst));
    assert_eq!(provider.request_count(), 3, "重试与后续文本步各请求一次");
    assert_eq!(count.load(Ordering::SeqCst), 2, "两次尝试各推测执行一次");
    let events = repositories
        .events
        .list_events(&session_id, 0, 200)
        .await
        .expect("事件列表")
        .events;
    let started = events
        .iter()
        .filter(|event| event.kind == EventKind::ToolCallStarted)
        .count();
    let completed = events
        .iter()
        .filter(|event| event.kind == EventKind::ToolCallCompleted)
        .count();
    assert_eq!(started, 1, "被重试丢弃的尝试不得提交 ToolCallStarted");
    assert_eq!(completed, 1, "只提交最终结果的 ToolCallCompleted");
}

#[tokio::test]
async fn mutating_tool_waits_until_response_settles() {
    for (name, parallel) in [(tools::WRITE_FILE, true), (tools::READ_FILE, false)] {
        let root = temp_root("oc-stream-tool-gate");
        let (repositories, session_id) = setup_session(&root).await;
        let executed = Arc::new(Notify::new());
        let count = Arc::new(AtomicUsize::new(0));
        let observed = Arc::new(AtomicBool::new(false));
        let provider = Arc::new(ScriptProvider::new(vec![
            script_with_wait(
                0,
                "call_1",
                name,
                r#"{"path":"a.txt"}"#,
                Arc::clone(&executed),
                Arc::clone(&observed),
            ),
            text_script("完成"),
        ]));
        let settings = HarnessSettings {
            parallel_tool_calls: parallel,
            ..HarnessSettings::default()
        };
        let driver = driver_with_tool(
            &repositories,
            Arc::clone(&provider),
            settings,
            Arc::new(SignalingTool {
                name,
                mutating: name == tools::WRITE_FILE,
                executed: Arc::clone(&executed),
                count: Arc::clone(&count),
            }),
            false,
        );
        let result = run_turn(&driver, &session_id).await;
        assert_eq!(result.status, TurnResultStatus::Completed);
        assert!(
            !observed.load(Ordering::SeqCst),
            "不可并发或并行关闭时不得在流中执行工具：{name}"
        );
        assert_eq!(
            count.load(Ordering::SeqCst),
            1,
            "正常路径应执行一次：{name}"
        );
    }
}
