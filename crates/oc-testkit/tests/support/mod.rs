//! 故障注入测试共享夹具：内存仓储、会话创建、AgentLoop 装配与响应构造。

#![allow(dead_code)]

use std::path::Path;
use std::sync::Arc;

use oc_core::harness::{
    AgentLoopDeps, AutoApprovalGateway, ChatMessage, ChatProvider, ChatRequest, ChatResponse,
    HarnessSettings, HookRegistry, InMemoryToolRegistry, ProviderToolCall, RulePolicyEvaluator,
    StateMachineAgentLoop, TokenUsage, ToolRegistry, default_code_rules,
};
use oc_core::{Repositories, SqliteDatabase};
use oc_protocol::{ApprovalDecision, CreateSessionParams, Event, MessageNode, MessageRole};

const PROJECT_NAME: &str = "fault-injection-test";
const SESSION_TITLE: &str = "fault-injection";
const EVENT_PAGE_LIMIT: u32 = 200;
const USAGE_INPUT_TOKENS: u64 = 10;
const USAGE_OUTPUT_TOKENS: u64 = 4;

/// 打开已执行 baseline 迁移的内存 SQLite 仓储集合。
pub async fn repositories() -> Repositories {
    SqliteDatabase::open_in_memory()
        .await
        .expect("打开内存数据库")
        .repositories()
}

/// 创建内存仓储并在给定工作目录下创建会话，返回 `(repositories, session_id)`。
pub async fn session(cwd: &Path) -> (Repositories, String) {
    let repositories = repositories().await;
    let session_id = create_session(&repositories, cwd).await;
    (repositories, session_id)
}

/// 在既有仓储上注册项目并创建会话。
pub async fn create_session(repositories: &Repositories, cwd: &Path) -> String {
    let project = repositories
        .projects
        .add_project(cwd.to_string_lossy().into_owned(), PROJECT_NAME.to_owned())
        .await
        .expect("注册测试项目");
    repositories
        .sessions
        .create_session(CreateSessionParams {
            project_id: project.id,
            title: SESSION_TITLE.to_owned(),
            mode: None,
            agent_profile: None,
            cwd: None,
            additional_dirs: Vec::new(),
            worktree: None,
        })
        .await
        .expect("创建测试会话")
        .id
}

/// 测试默认 Harness 设置：关闭用户技能目录扫描，避免宿主环境影响。
pub fn settings() -> HarnessSettings {
    let mut settings = HarnessSettings::default();
    settings.skills.enabled = false;
    settings
}

/// 使用生产端口装配 AgentLoop（自动审批放行，便于聚焦故障注入路径）。
pub fn build_loop(
    repositories: &Repositories,
    provider: Arc<dyn ChatProvider>,
    tools: Arc<dyn ToolRegistry>,
    settings: HarnessSettings,
) -> StateMachineAgentLoop {
    StateMachineAgentLoop::new(AgentLoopDeps {
        repositories: repositories.clone(),
        provider,
        tools,
        policy: Arc::new(RulePolicyEvaluator::new(default_code_rules())),
        approvals: Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
        settings: Arc::new(settings),
        hooks: Arc::new(HookRegistry::empty()),
    })
}

/// 使用内置 code 工具装配 AgentLoop。
pub fn build_code_loop(
    repositories: &Repositories,
    provider: Arc<dyn ChatProvider>,
    settings: HarnessSettings,
) -> StateMachineAgentLoop {
    build_loop(
        repositories,
        provider,
        Arc::new(InMemoryToolRegistry::builtin_code()),
        settings,
    )
}

/// 构造带固定 token 用量的最终文本响应。
pub fn final_response(content: &str) -> ChatResponse {
    ChatResponse {
        content: Some(content.to_owned()),
        usage: usage(),
        finish_reason: Some("stop".to_owned()),
        ..ChatResponse::default()
    }
}

/// 构造单次工具调用响应。
pub fn tool_response(call_id: &str, tool_name: &str, arguments: &str) -> ChatResponse {
    ChatResponse {
        tool_calls: vec![ProviderToolCall {
            id: call_id.to_owned(),
            name: tool_name.to_owned(),
            arguments: arguments.to_owned(),
        }],
        usage: usage(),
        finish_reason: Some("tool_calls".to_owned()),
        ..ChatResponse::default()
    }
}

/// 构造最小 Provider 请求。
pub fn sample_request(model: &str, prompt: &str) -> ChatRequest {
    ChatRequest {
        model: model.to_owned(),
        messages: vec![ChatMessage::system("系统提示"), ChatMessage::user(prompt)],
        tools: Vec::new(),
        structured_output: None,
        prompt_cache: None,
        max_output_tokens: None,
        reasoning_effort: None,
    }
}

/// 读取会话全部事件（测试场景事件数小于单页上限）。
pub async fn events(repositories: &Repositories, session_id: &str) -> Vec<Event> {
    repositories
        .events
        .list_events(session_id, 0, EVENT_PAGE_LIMIT)
        .await
        .expect("读取事件")
        .events
}

/// 读取会话全部消息。
pub async fn messages(repositories: &Repositories, session_id: &str) -> Vec<MessageNode> {
    repositories
        .messages
        .list_messages(session_id)
        .await
        .expect("读取消息")
}

/// 统计指定角色的消息数量。
pub fn count_role(messages: &[MessageNode], role: MessageRole) -> usize {
    messages
        .iter()
        .filter(|message| message.role == role)
        .count()
}

fn usage() -> TokenUsage {
    TokenUsage {
        input_tokens: USAGE_INPUT_TOKENS,
        output_tokens: USAGE_OUTPUT_TOKENS,
        cache_read_tokens: 0,
        cache_write_tokens: 0,
    }
}
