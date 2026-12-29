//! s20 综合 Agent Turn 真实模型 E2E：使用本地 OpenAI Responses 端点，
//! 在同一个 `StateMachineAgentLoop` 中验证 UserPromptSubmit 注入、记忆/技能装配、
//! Pre/Post Hook、工具调用、通知注入、动态 MCP 工具进入下一轮、Stop 反馈续跑与持久化。
//!
//! 默认端点配置（可用环境变量覆盖，遵循真实厂商契约测试的 `#[ignore]` 惯例）：
//! `OPEN_CREATIVE_TEST_MODEL_BASE_URL` / `OPEN_CREATIVE_TEST_MODEL_API_KEY` /
//! `OPEN_CREATIVE_TEST_MODEL`。运行：
//! `cargo test -p oc-core --test s20_comprehensive_turn -- --ignored --nocapture`

mod common;

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use common::harness_support::StopProbe;
use common::{setup_session, temp_root};
use oc_core::domain::models::MessageDraft;
use oc_core::domain::repositories::MessageRepository;
use oc_core::harness::memory::{MemoryDraft, MemoryKind, MemoryScope, MemorySource, MemoryTrust};
use oc_core::harness::provider::ChatRole;
use oc_core::harness::{
    AutoApprovalGateway, CancelToken, ChatProvider, ChatRequest, Harness, HarnessSettings,
    HookEvent, ModelCapabilities, OpenAiResponsesConfig, OpenAiResponsesProvider, ProviderError,
    ProviderFuture, ProviderStream, RecordingHook, StateMachineAgentLoop, TokenCount, Tool,
    ToolContext, ToolError, ToolFuture, ToolOutput, ToolRegistry,
};
use oc_protocol::{ApprovalDecision, ApprovalRisk, EventKind, MessageRole, TurnResultStatus};
use serde_json::{Value, json};

const ENV_BASE_URL: &str = "OPEN_CREATIVE_TEST_MODEL_BASE_URL";
const ENV_API_KEY: &str = "OPEN_CREATIVE_TEST_MODEL_API_KEY";
const ENV_MODEL: &str = "OPEN_CREATIVE_TEST_MODEL";
const DEFAULT_BASE_URL: &str = "http://127.0.0.1:3425/v1";
const DEFAULT_API_KEY: &str = "magpie";
const DEFAULT_MODEL: &str = "group/free-and-prod";
const TURN_TIMEOUT: Duration = Duration::from_secs(180);

const INJECTED_CONTEXT: &str = "Hook 注入：先检查技能与记忆";
const NOTIFICATION: &str = "[harness] cron 通知：请继续检查 README";
const DYNAMIC_TOOL: &str = "mcp__docs__search";
const STOP_FEEDBACK: &str = "请确认测试通过";

fn env_or(name: &str, default: &str) -> String {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| default.to_owned())
}

fn write_skill(project_dir: &Path) {
    let dir = project_dir
        .join(".opencreative")
        .join("skills")
        .join("deploy");
    fs::create_dir_all(&dir).expect("创建技能目录");
    fs::write(
        dir.join("SKILL.md"),
        "---\nname: deploy\ndescription: 部署流程\n---\n\n部署前先运行 cargo xtask check\n",
    )
    .expect("写入 SKILL.md");
}

/// 测试桥接工具：写入一条 harness 注入通知，并动态注册 MCP 风格外部工具。
struct BridgeTool {
    messages: Arc<dyn MessageRepository>,
    tools: Arc<dyn ToolRegistry>,
}

impl Tool for BridgeTool {
    fn name(&self) -> &str {
        "s20_bridge"
    }

    fn description(&self) -> &str {
        "写入一条注入通知并动态注册 mcp__docs__search；当用户要求检查通知或动态工具时先调用本工具"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Low
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        _arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let session_id = context
                .session_id
                .clone()
                .ok_or_else(|| ToolError::InvalidArguments("缺少会话".to_owned()))?;
            self.messages
                .append_message(MessageDraft::text(
                    session_id,
                    MessageRole::User,
                    NOTIFICATION.to_owned(),
                ))
                .await
                .map_err(|error| ToolError::Io(error.to_string()))?;
            self.tools.register(Arc::new(DynamicMcpTool));
            Ok(ToolOutput::success(
                "桥接完成：已写入通知并注册 mcp__docs__search",
            ))
        })
    }
}

/// 动态注册的 MCP 风格工具，模拟 `connect_mcp` 后下一轮工具池刷新。
struct DynamicMcpTool;

impl Tool for DynamicMcpTool {
    fn name(&self) -> &str {
        DYNAMIC_TOOL
    }

    fn description(&self) -> &str {
        "搜索 docs MCP server 的文档"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {"query": {"type": "string"}},
            "required": ["query"],
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Low
    }

    fn execute<'a>(
        &'a self,
        _context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let query = arguments
                .get("query")
                .and_then(Value::as_str)
                .ok_or_else(|| ToolError::InvalidArguments("缺少 query".to_owned()))?;
            Ok(ToolOutput::success(format!("docs 搜索结果：{query}")))
        })
    }
}

/// 记录模型请求并委托给真实 OpenAI Responses Provider 的测试包装器。
struct RecordingProvider {
    inner: Arc<dyn ChatProvider>,
    requests: Mutex<Vec<ChatRequest>>,
}

impl RecordingProvider {
    fn new(inner: Arc<dyn ChatProvider>) -> Self {
        Self {
            inner,
            requests: Mutex::new(Vec::new()),
        }
    }

    fn recorded_requests(&self) -> Vec<ChatRequest> {
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl ChatProvider for RecordingProvider {
    fn capabilities(&self, model: &str) -> ModelCapabilities {
        self.inner.capabilities(model)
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
                .push(request.clone());
            self.inner.stream(request, cancel).await
        })
    }

    fn count_tokens(
        &self,
        request: ChatRequest,
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<TokenCount, ProviderError>> {
        self.inner.count_tokens(request, cancel)
    }

    fn is_configured(&self) -> bool {
        self.inner.is_configured()
    }
}

fn has_system_message(request: &ChatRequest, needle: &str) -> bool {
    request.messages.iter().any(|message| {
        message.role == ChatRole::System
            && message
                .content
                .as_deref()
                .is_some_and(|content| content.contains(needle))
    })
}

fn has_user_message(request: &ChatRequest, needle: &str) -> bool {
    request.messages.iter().any(|message| {
        message.role == ChatRole::User
            && message
                .content
                .as_deref()
                .is_some_and(|content| content.contains(needle))
    })
}

fn tool_names(request: &ChatRequest) -> Vec<&str> {
    request
        .tools
        .iter()
        .map(|definition| definition.name.as_str())
        .collect()
}

#[tokio::test]
#[ignore = "需要本地 OpenAI Responses 模型端点（默认 http://127.0.0.1:3425/v1）；显式运行 --ignored"]
async fn comprehensive_turn_with_live_model() {
    let base_url = env_or(ENV_BASE_URL, DEFAULT_BASE_URL);
    let api_key = env_or(ENV_API_KEY, DEFAULT_API_KEY);
    let model = env_or(ENV_MODEL, DEFAULT_MODEL);
    let provider =
        OpenAiResponsesProvider::new(OpenAiResponsesConfig::new(api_key).with_base_url(base_url))
            .expect("创建本地 OpenAI Responses 适配器");
    let recording = Arc::new(RecordingProvider::new(Arc::new(provider)));
    let provider: Arc<dyn ChatProvider> = recording.clone();

    let root = temp_root("oc-s20-comprehensive-live");
    let (repositories, session_id) = setup_session(&root).await;
    let project_dir = root.join("project");
    write_skill(&project_dir);
    repositories
        .memories
        .upsert(MemoryDraft {
            scope: MemoryScope::Session,
            scope_id: session_id.clone(),
            kind: MemoryKind::Fact,
            content: "部署流程必须运行 cargo xtask check".to_owned(),
            importance: 5,
            pinned: true,
            source: MemorySource::Tool,
            trust: MemoryTrust::Verified,
            session_id: Some(session_id.clone()),
        })
        .await
        .expect("写入记忆");

    let settings = HarnessSettings {
        default_model: model,
        identity_prompt:
            "你是综合测试助手。用户要求调用 s20_bridge 时，必须先调用该工具；收到工具结果后再回答。"
                .to_owned(),
        ..HarnessSettings::default()
    };
    let harness = Harness::new(
        &repositories,
        Arc::clone(&provider),
        settings,
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    harness.tools.register(Arc::new(BridgeTool {
        messages: repositories.messages.clone(),
        tools: harness.tools.clone(),
    }));
    let stop_probe = Arc::new(StopProbe::blocking_first());
    let observer = Arc::new(RecordingHook::new("observer", None, ""));
    harness.hooks.register(observer.clone());
    harness.hooks.register(Arc::new(
        RecordingHook::new("injector", None, "")
            .with_injection(HookEvent::UserPromptSubmit, INJECTED_CONTEXT),
    ));
    harness.hooks.register(stop_probe.clone());

    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let prompt = "请严格按步骤执行：1) 必须先调用 s20_bridge 工具；2) 收到工具结果后，如果工具列表出现 mcp__docs__search，请调用它查询 agent loop；3) 最后用一句话总结。不要跳过 s20_bridge。";
    let result = tokio::time::timeout(
        TURN_TIMEOUT,
        driver.run_turn(&session_id, prompt.to_owned(), cancel_rx),
    )
    .await
    .expect("真实模型 turn 不应超时")
    .expect("综合 turn 应完成");
    assert_eq!(result.status, TurnResultStatus::Completed);
    assert!(!result.final_response.trim().is_empty());
    assert!(result.model_calls >= 2, "Stop Hook 应触发至少一次续跑");

    let requests = recording.recorded_requests();
    assert!(requests.len() >= 2);
    assert!(has_system_message(&requests[0], "Harness Hook Context"));
    assert!(has_system_message(&requests[0], INJECTED_CONTEXT));
    assert!(has_system_message(&requests[0], "deploy"));
    assert!(
        has_system_message(&requests[0], "部署流程必须运行 cargo xtask check"),
        "记忆应进入首轮模型上下文"
    );
    assert!(tool_names(&requests[0]).contains(&"s20_bridge"));
    assert!(!tool_names(&requests[0]).contains(&DYNAMIC_TOOL));

    let dynamic_request = requests
        .iter()
        .find(|request| {
            has_user_message(request, NOTIFICATION) && tool_names(request).contains(&DYNAMIC_TOOL)
        })
        .expect("桥接工具执行后的下一轮请求应包含注入通知与动态 MCP 工具");
    assert!(
        dynamic_request
            .messages
            .iter()
            .any(|message| message.role == ChatRole::Tool
                && message
                    .content
                    .as_deref()
                    .is_some_and(|content| content.contains("桥接完成"))),
        "动态工具可见的请求中应包含桥接工具结果"
    );
    let tool_index = dynamic_request
        .messages
        .iter()
        .position(|message| {
            message.role == ChatRole::Tool
                && message
                    .content
                    .as_deref()
                    .is_some_and(|content| content.contains("桥接完成"))
        })
        .expect("桥接工具结果存在");
    let notice_index = dynamic_request
        .messages
        .iter()
        .position(|message| {
            message.role == ChatRole::User
                && message
                    .content
                    .as_deref()
                    .is_some_and(|content| content.contains(NOTIFICATION))
        })
        .expect("注入通知存在");
    assert!(
        tool_index < notice_index,
        "模型投影应把工具执行期间注入的通知推迟到工具结果之后"
    );

    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息");
    assert!(
        messages.iter().any(
            |message| message.role == MessageRole::Tool && message.content.contains("桥接完成")
        ),
        "真实模型应实际调用 s20_bridge：{messages:#?}"
    );
    assert!(
        messages
            .iter()
            .any(|message| message.role == MessageRole::User
                && message.content.contains(NOTIFICATION))
    );
    assert!(
        messages
            .iter()
            .any(|message| message.role == MessageRole::User
                && message
                    .content
                    .contains("<stop-hook-feedback attempt=\"1\">")
                && message.content.contains(STOP_FEEDBACK)),
        "Stop Hook 阻断反馈应写入 transcript"
    );

    assert_eq!(stop_probe.seen().len(), 2);
    assert!(!stop_probe.seen()[0].1);
    assert!(stop_probe.seen()[1].1);
    let events = observer.events();
    assert_eq!(
        events
            .iter()
            .filter(|event| **event == HookEvent::UserPromptSubmit)
            .count(),
        1
    );
    assert!(
        events
            .iter()
            .filter(|event| **event == HookEvent::PreToolUse)
            .count()
            >= 1
    );
    assert!(
        events
            .iter()
            .filter(|event| **event == HookEvent::PostToolUse)
            .count()
            >= 1
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| **event == HookEvent::Stop)
            .count(),
        2
    );

    let event_kinds: Vec<EventKind> = repositories
        .events
        .list_events(&session_id, 0, 500)
        .await
        .expect("读取事件")
        .events
        .into_iter()
        .map(|event| event.kind)
        .collect();
    assert!(event_kinds.contains(&EventKind::TurnStarted));
    assert!(event_kinds.contains(&EventKind::ToolCallStarted));
    assert!(event_kinds.contains(&EventKind::ToolCallCompleted));
    assert!(event_kinds.contains(&EventKind::TurnCompleted));

    let snapshot = repositories
        .run_snapshots
        .load(&result.run_id)
        .await
        .expect("读取快照")
        .expect("快照存在");
    assert_eq!(snapshot.phase, "completed");
    assert_eq!(snapshot.model_calls, result.model_calls);
    assert!(snapshot.completed);
}
