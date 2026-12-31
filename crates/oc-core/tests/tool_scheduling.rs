//! 并行工具调度集成测试：只读并发、写类独占、结果保序与开关生效。

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::harness_support::final_response;
use common::{setup_session, temp_root};
use oc_core::harness::{
    AgentLoopDeps, AutoApprovalGateway, ChatProvider, ChatResponse, HarnessSettings, HookRegistry,
    InMemoryToolRegistry, ProviderToolCall, RulePolicyEvaluator, StateMachineAgentLoop, Tool,
    ToolContext, ToolError, ToolFuture, ToolOutput, default_code_rules,
};
use oc_protocol::{ApprovalDecision, ApprovalRisk, TurnResultStatus};
use serde_json::{Value, json};

/// 并发探针工具：记录同时在执行的调用峰值，并让出调度以允许其它调用并发进入。
struct ConcurrencyProbe {
    name: &'static str,
    risk: ApprovalRisk,
    safe_label: Option<&'static str>,
    in_flight: Arc<AtomicUsize>,
    peak: Arc<AtomicUsize>,
}

impl Tool for ConcurrencyProbe {
    fn name(&self) -> &str {
        self.name
    }

    fn description(&self) -> &str {
        "并发探针"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {"label": {"type": "string"}},
            "required": ["label"],
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        self.risk
    }

    fn concurrency_safe(&self, arguments: &Value) -> bool {
        if let Some(label) = self.safe_label {
            return arguments["label"].as_str() == Some(label);
        }
        let capabilities = self.capabilities();
        capabilities.read_only && !capabilities.mutating
    }

    fn execute<'a>(
        &'a self,
        _context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let current = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
            self.peak.fetch_max(current, Ordering::SeqCst);
            // 留出足够的重叠窗口：执行器在进入工具前会写事件（单写者 SQLite 串行），
            // 只有工具本体真正挂起时并发调用才会重叠。
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            self.in_flight.fetch_sub(1, Ordering::SeqCst);
            let label = arguments["label"].as_str().unwrap_or_default().to_owned();
            Ok(ToolOutput::success(format!("done:{label}")))
        })
    }
}

fn call_response(calls: &[(&str, &str, &str)]) -> ChatResponse {
    ChatResponse {
        content: None,
        reasoning: Vec::new(),
        tool_calls: calls
            .iter()
            .map(|(id, name, label)| ProviderToolCall {
                id: (*id).to_owned(),
                name: (*name).to_owned(),
                arguments: json!({"label": label}).to_string(),
            })
            .collect(),
        usage: Default::default(),
        structured_output: None,
        finish_reason: None,
    }
}

struct ProbeHarness {
    repositories: oc_core::Repositories,
    session_id: String,
    peak: Arc<AtomicUsize>,
    registry: Arc<InMemoryToolRegistry>,
}

async fn build_harness(prefix: &str) -> ProbeHarness {
    let root = temp_root(prefix);
    let (repositories, session_id) = setup_session(&root).await;
    let in_flight = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let registry = InMemoryToolRegistry::new()
        .with_tool(Arc::new(ConcurrencyProbe {
            name: "probe_read",
            risk: ApprovalRisk::Low,
            safe_label: None,
            in_flight: Arc::clone(&in_flight),
            peak: Arc::clone(&peak),
        }))
        .with_tool(Arc::new(ConcurrencyProbe {
            name: "probe_write",
            risk: ApprovalRisk::Medium,
            safe_label: None,
            in_flight: Arc::clone(&in_flight),
            peak: Arc::clone(&peak),
        }))
        .with_tool(Arc::new(ConcurrencyProbe {
            name: "probe_arg",
            risk: ApprovalRisk::Low,
            safe_label: Some("safe"),
            in_flight,
            peak: Arc::clone(&peak),
        }));
    ProbeHarness {
        repositories,
        session_id,
        peak,
        registry: Arc::new(registry),
    }
}

async fn run_batch(
    case: ProbeHarness,
    settings: HarnessSettings,
    calls: &[(&str, &str, &str)],
) -> Vec<String> {
    let provider_list = Arc::new(oc_core::harness::MockProvider::new(vec![
        call_response(calls),
        final_response("完成"),
    ]));
    let provider_dyn: Arc<dyn ChatProvider> = provider_list.clone();
    let driver = StateMachineAgentLoop::new(AgentLoopDeps {
        repositories: case.repositories.clone(),
        provider: provider_dyn,
        tools: Arc::clone(&case.registry) as Arc<dyn oc_core::harness::ToolRegistry>,
        policy: Arc::new(RulePolicyEvaluator::new(default_code_rules())),
        approvals: Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
        settings: Arc::new(settings),
        hooks: Arc::new(HookRegistry::empty()),
    });
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let result = driver
        .run_turn(&case.session_id, "并发探针".to_owned(), cancel_rx)
        .await
        .expect("turn 应完成");
    assert_eq!(result.status, TurnResultStatus::Completed);
    let messages = case
        .repositories
        .messages
        .list_messages(&case.session_id)
        .await
        .expect("读取消息");
    let mut tool_outputs: Vec<String> = messages
        .into_iter()
        .filter(|message| message.role == oc_protocol::MessageRole::Tool)
        .map(|message| message.content)
        .collect();
    tool_outputs.retain(|content| !content.is_empty());
    tool_outputs
}

#[tokio::test]
async fn read_only_tools_run_concurrently_and_keep_request_order() {
    let case = build_harness("oc-parallel-read").await;
    let peak = Arc::clone(&case.peak);
    let outputs = run_batch(
        case,
        HarnessSettings::default(),
        &[
            ("c1", "probe_read", "first"),
            ("c2", "probe_read", "second"),
            ("c3", "probe_read", "third"),
        ],
    )
    .await;
    assert!(
        peak.load(Ordering::SeqCst) >= 2,
        "只读工具应并发执行，实际峰值 {}",
        peak.load(Ordering::SeqCst)
    );
    assert_eq!(
        outputs,
        vec![
            "done:first".to_owned(),
            "done:second".to_owned(),
            "done:third".to_owned()
        ]
    );
}

#[tokio::test]
async fn mutating_tool_never_overlaps_with_read_only_tools() {
    let case = build_harness("oc-parallel-write").await;
    let peak = Arc::clone(&case.peak);
    let outputs = run_batch(
        case,
        HarnessSettings::default(),
        &[
            ("c1", "probe_read", "read-a"),
            ("c2", "probe_write", "write-b"),
            ("c3", "probe_read", "read-c"),
        ],
    )
    .await;
    assert_eq!(peak.load(Ordering::SeqCst), 1, "写类工具必须独占执行");
    assert_eq!(
        outputs,
        vec![
            "done:read-a".to_owned(),
            "done:write-b".to_owned(),
            "done:read-c".to_owned()
        ]
    );
}

#[tokio::test]
async fn concurrency_safe_override_uses_actual_arguments() {
    let concurrent = build_harness("oc-parallel-args-safe").await;
    let peak = Arc::clone(&concurrent.peak);
    let outputs = run_batch(
        concurrent,
        HarnessSettings::default(),
        &[("c1", "probe_arg", "safe"), ("c2", "probe_arg", "safe")],
    )
    .await;
    assert_eq!(
        outputs,
        vec!["done:safe".to_owned(), "done:safe".to_owned()]
    );
    assert!(peak.load(Ordering::SeqCst) >= 2, "安全参数应并发执行");

    let exclusive = build_harness("oc-parallel-args-unsafe").await;
    let peak = Arc::clone(&exclusive.peak);
    let outputs = run_batch(
        exclusive,
        HarnessSettings::default(),
        &[("c1", "probe_arg", "safe"), ("c2", "probe_arg", "unsafe")],
    )
    .await;
    assert_eq!(
        outputs,
        vec!["done:safe".to_owned(), "done:unsafe".to_owned()]
    );
    assert_eq!(peak.load(Ordering::SeqCst), 1, "不安全参数必须独占");
}

#[tokio::test]
async fn disabling_parallel_tool_calls_serializes_read_only_tools() {
    let case = build_harness("oc-parallel-off").await;
    let peak = Arc::clone(&case.peak);
    let settings = HarnessSettings {
        parallel_tool_calls: false,
        ..HarnessSettings::default()
    };
    let outputs = run_batch(
        case,
        settings,
        &[("c1", "probe_read", "a"), ("c2", "probe_read", "b")],
    )
    .await;
    assert_eq!(peak.load(Ordering::SeqCst), 1, "关闭开关后必须串行");
    assert_eq!(outputs, vec!["done:a".to_owned(), "done:b".to_owned()]);
}

#[tokio::test]
async fn max_parallel_limit_of_one_serializes_read_only_tools() {
    let case = build_harness("oc-parallel-limit-one").await;
    let peak = Arc::clone(&case.peak);
    let settings = HarnessSettings {
        max_parallel_tool_calls: 1,
        ..HarnessSettings::default()
    };
    let _ = run_batch(
        case,
        settings,
        &[("c1", "probe_read", "a"), ("c2", "probe_read", "b")],
    )
    .await;
    assert_eq!(peak.load(Ordering::SeqCst), 1, "上限为 1 时必须串行");
}

#[tokio::test]
async fn parallel_config_seeds_are_queryable() {
    let repositories = oc_core::SqliteDatabase::open_in_memory()
        .await
        .expect("打开内存库")
        .repositories();
    let definitions = common::config_support::service_for(&repositories)
        .list_definitions(oc_core::config_system::ConfigFilter {
            category: Some("harness".to_owned()),
            tag: Some("concurrency".to_owned()),
        })
        .await
        .expect("查询并发配置");
    assert_eq!(definitions.len(), 2, "应有两条并发相关配置");
    assert!(
        definitions
            .iter()
            .any(|entry| entry.default_value == json!(true))
    );
    assert!(
        definitions
            .iter()
            .any(|entry| entry.default_value == json!(4))
    );
}
