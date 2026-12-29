//! 工具故障注入集成测试：副作用前后失败与超大输出 Spill。

mod support;

use std::sync::Arc;

use oc_core::harness::{InMemoryToolRegistry, Tool, ToolOutput, ToolRegistry};
use oc_protocol::{EventKind, MessageRole, TurnResultStatus};
use oc_testkit::{
    FaultInjectingTool, ScriptedTool, TestDir, ToolFault, Trigger, assert_contiguous_event_seq,
    count_events,
};

const INNER_TOOL: &str = "echo_tool";
const TOOL_ARGS: &str = "{}";
const PROMPT: &str = "请调用工具";
const SPILL_MARKER: &str = "spill:";

fn registry_with(tool: Arc<dyn Tool>) -> Arc<dyn ToolRegistry> {
    Arc::new(InMemoryToolRegistry::new().with_tool(tool))
}

fn tool_messages(messages: &[oc_protocol::MessageNode]) -> Vec<&str> {
    messages
        .iter()
        .filter(|message| message.role == MessageRole::Tool)
        .map(|message| message.content.as_str())
        .collect()
}

#[tokio::test]
async fn tool_failure_before_side_effect_is_reported_and_inner_not_executed() {
    let dir = TestDir::new("fault-tool-before").expect("创建测试目录");
    let (repos, session) = support::session(dir.path()).await;
    let inner = Arc::new(ScriptedTool::new(
        INNER_TOOL,
        ToolOutput::success("内部结果"),
    ));
    let faulty = Arc::new(FaultInjectingTool::new(
        inner.clone() as Arc<dyn Tool>,
        Trigger::Once(1),
        ToolFault::FailBefore("模拟依赖进程崩溃".to_owned()),
    ));
    let provider = Arc::new(oc_core::harness::MockProvider::new(vec![
        support::tool_response("call-1", INNER_TOOL, TOOL_ARGS),
        support::final_response("已收到工具失败并继续"),
    ]));
    let driver = support::build_loop(
        &repos,
        provider,
        registry_with(faulty.clone() as Arc<dyn Tool>),
        support::settings(),
    );

    let (_tx, cancel) = tokio::sync::watch::channel(false);
    let result = driver
        .run_turn(&session, PROMPT.to_owned(), cancel)
        .await
        .expect("工具失败应回传模型并完成");
    assert_eq!(result.status, TurnResultStatus::Completed);
    assert_eq!(inner.calls(), 0, "副作用前失败不得执行内部工具");
    assert_eq!(faulty.injector().calls(), 1);
    assert_eq!(faulty.injector().injections(), 1);
    let messages = support::messages(&repos, &session).await;
    let tool_texts = tool_messages(&messages);
    assert_eq!(tool_texts.len(), 1);
    assert!(
        tool_texts[0].contains("模拟依赖进程崩溃"),
        "工具失败应回传模型：{}",
        tool_texts[0]
    );
    let events = support::events(&repos, &session).await;
    assert_contiguous_event_seq(&events);
    assert_eq!(count_events(&events, EventKind::ToolCallStarted), 1);
    assert_eq!(count_events(&events, EventKind::ToolCallCompleted), 1);
}

#[tokio::test]
async fn tool_failure_after_side_effect_keeps_side_effect_visible() {
    let dir = TestDir::new("fault-tool-after").expect("创建测试目录");
    let (repos, session) = support::session(dir.path()).await;
    let inner = Arc::new(ScriptedTool::new(
        INNER_TOOL,
        ToolOutput::success("副作用已生效"),
    ));
    let faulty = Arc::new(FaultInjectingTool::new(
        inner.clone() as Arc<dyn Tool>,
        Trigger::Once(1),
        ToolFault::FailAfter("副作用后结果读取失败".to_owned()),
    ));
    let provider = Arc::new(oc_core::harness::MockProvider::new(vec![
        support::tool_response("call-1", INNER_TOOL, TOOL_ARGS),
        support::final_response("已处理副作用后失败"),
    ]));
    let driver = support::build_loop(
        &repos,
        provider,
        registry_with(faulty.clone() as Arc<dyn Tool>),
        support::settings(),
    );

    let (_tx, cancel) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session, PROMPT.to_owned(), cancel)
        .await
        .expect("工具失败应回传模型并完成");
    assert_eq!(inner.calls(), 1, "副作用必须已经发生");
    assert_eq!(faulty.injector().injections(), 1);
    let messages = support::messages(&repos, &session).await;
    let tool_texts = tool_messages(&messages);
    assert_eq!(tool_texts.len(), 1);
    assert!(tool_texts[0].contains("副作用后结果读取失败"));
    let events = support::events(&repos, &session).await;
    assert_contiguous_event_seq(&events);
}

#[tokio::test]
async fn oversized_tool_output_is_truncated_and_spilled() {
    let dir = TestDir::new("fault-tool-spill").expect("创建测试目录");
    let (repos, session) = support::session(dir.path()).await;
    let full_output = "x".repeat(512);
    let tool = Arc::new(ScriptedTool::new(
        INNER_TOOL,
        ToolOutput::success(full_output.clone()),
    ));
    let provider = Arc::new(oc_core::harness::MockProvider::new(vec![
        support::tool_response("call-1", INNER_TOOL, TOOL_ARGS),
        support::final_response("完成"),
    ]));
    let mut settings = support::settings();
    settings.max_tool_output_chars = 64;
    let driver = support::build_loop(
        &repos,
        provider,
        registry_with(tool as Arc<dyn Tool>),
        settings,
    );

    let (_tx, cancel) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session, PROMPT.to_owned(), cancel)
        .await
        .expect("超大输出应被截断而不失败");
    let messages = support::messages(&repos, &session).await;
    let tool_texts = tool_messages(&messages);
    assert_eq!(tool_texts.len(), 1);
    let content = tool_texts[0];
    assert!(content.starts_with(&"x".repeat(64)));
    assert!(
        content.contains(SPILL_MARKER),
        "应包含 Spill 引用：{content}"
    );

    let spill_id = extract_spill_id(content);
    let stored = repos
        .spills
        .load(&spill_id)
        .await
        .expect("读取 Spill")
        .expect("Spill 内容存在");
    assert_eq!(stored, full_output);
    let events = support::events(&repos, &session).await;
    assert_contiguous_event_seq(&events);
}

fn extract_spill_id(content: &str) -> String {
    let start = content.find(SPILL_MARKER).expect("应包含 spill: 标记") + SPILL_MARKER.len();
    content[start..]
        .chars()
        .take_while(|character| character.is_ascii_alphanumeric() || *character == '-')
        .collect()
}
