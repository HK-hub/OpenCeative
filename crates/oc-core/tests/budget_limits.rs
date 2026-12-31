//! 预算管理器、配置种子与 Driver 硬限制测试。

mod common;

use std::sync::Arc;

use common::config_support::{service_for, write};
use common::{
    TEST_AUTH_TOKEN, in_memory_repositories, initialized_state, setup_session, temp_root,
};
use oc_agent::{
    AgentSettings, DEFAULT_MAX_COST_MICROS, DEFAULT_MAX_OUTPUT_TOKENS, DEFAULT_MAX_TOOL_CALLS,
    DEFAULT_MAX_TOTAL_TOKENS, DEFAULT_MAX_WALL_TIME_MS,
};
use oc_core::config_system::{ConfigError, ConfigFilter, ConfigScopeType};
use oc_core::harness::{
    BudgetKind, BudgetLimits, BudgetManager, BudgetUsageUpdate, ChatProvider, ChatResponse,
    HarnessSettings, InMemoryBudgetManager, MockProvider, ProviderToolCall, TokenUsage,
};
use oc_core::{CoreService, Repositories, RuntimeConfig, RuntimeConfigError};
use oc_protocol::{EventKind, MessageRole, RequestId, RpcRequest, TurnStartParams, methods};
use serde_json::json;

fn limits() -> BudgetLimits {
    BudgetLimits {
        max_tool_calls: 2,
        max_total_tokens: 100,
        max_output_tokens: 50,
        max_cost_micros: 100,
        max_wall_time_ms: 10,
    }
}

#[test]
fn budget_manager_enforces_tool_token_output_cost_and_wall_limits() {
    let manager = InMemoryBudgetManager::new();
    manager.begin_run("tools", limits(), 0);
    manager.reserve_tool_calls("tools", 2).expect("额度内预留");
    let exceeded = manager
        .reserve_tool_calls("tools", 1)
        .expect_err("工具预算耗尽");
    assert_eq!(exceeded.kind, BudgetKind::ToolCalls);
    assert_eq!(manager.snapshot("tools", 0).usage.tool_calls, 2);

    manager
        .record_model_usage(
            "tools",
            BudgetUsageUpdate {
                total_tokens: 60,
                output_tokens: 30,
                cost_micros: 50,
            },
        )
        .expect("首次用量合法");
    let exceeded = manager
        .record_model_usage(
            "tools",
            BudgetUsageUpdate {
                total_tokens: 50,
                output_tokens: 10,
                cost_micros: 10,
            },
        )
        .expect_err("总 token 超限");
    assert_eq!(exceeded.kind, BudgetKind::TotalTokens);
    assert_eq!(exceeded.used, 110);
    assert_eq!(manager.snapshot("tools", 0).usage.total_tokens, 110);

    manager.begin_run("output", limits(), 0);
    let exceeded = manager
        .record_model_usage(
            "output",
            BudgetUsageUpdate {
                total_tokens: 20,
                output_tokens: 51,
                cost_micros: 0,
            },
        )
        .expect_err("输出 token 超限");
    assert_eq!(exceeded.kind, BudgetKind::OutputTokens);

    manager.begin_run("cost", limits(), 0);
    let exceeded = manager
        .record_model_usage(
            "cost",
            BudgetUsageUpdate {
                total_tokens: 1,
                output_tokens: 1,
                cost_micros: 101,
            },
        )
        .expect_err("成本超限");
    assert_eq!(exceeded.kind, BudgetKind::CostMicros);

    manager.begin_run("wall", limits(), 1_000);
    manager.check_wall_time("wall", 1_009).expect("未到上限");
    let exceeded = manager
        .check_wall_time("wall", 1_010)
        .expect_err("墙钟到期");
    assert_eq!(exceeded.kind, BudgetKind::WallTimeMs);
    assert_eq!(exceeded.used, 10);
}

#[tokio::test]
async fn budget_config_seeds_resolve_and_enforce_cross_field_validation() {
    let repositories = in_memory_repositories().await;
    let service = service_for(&repositories);
    let budget_definitions = service
        .list_definitions(ConfigFilter {
            category: Some("harness".to_owned()),
            tag: Some("budget".to_owned()),
        })
        .await
        .expect("查询预算配置");
    assert_eq!(budget_definitions.len(), 6, "模型步数 + 5 类新预算");

    let runtime = RuntimeConfig::resolve(&service, &Default::default())
        .await
        .expect("解析默认预算");
    let agent = &runtime.settings.agent;
    assert_eq!(agent.max_tool_calls, DEFAULT_MAX_TOOL_CALLS);
    assert_eq!(agent.max_total_tokens, DEFAULT_MAX_TOTAL_TOKENS);
    assert_eq!(agent.max_output_tokens, DEFAULT_MAX_OUTPUT_TOKENS);
    assert_eq!(agent.max_cost_micros, DEFAULT_MAX_COST_MICROS);
    assert_eq!(agent.max_wall_time_ms, DEFAULT_MAX_WALL_TIME_MS);

    let invalid_zero = service
        .set(write(
            "agent.max_tool_calls",
            ConfigScopeType::User,
            "",
            json!(0),
        ))
        .await
        .expect_err("0 工具预算必须被配置校验拒绝");
    assert!(matches!(invalid_zero, ConfigError::InvalidValue(_)));

    service
        .set(write(
            "agent.max_total_tokens",
            ConfigScopeType::User,
            "",
            json!(100),
        ))
        .await
        .expect("写入总 token 上限");
    service
        .set(write(
            "agent.max_output_tokens",
            ConfigScopeType::User,
            "",
            json!(200),
        ))
        .await
        .expect("基础范围合法");
    let invalid = RuntimeConfig::resolve(&service, &Default::default())
        .await
        .expect_err("输出预算不能高于总预算");
    assert!(matches!(
        invalid,
        RuntimeConfigError::Settings(oc_core::harness::HarnessSettingsError::Agent(
            oc_agent::AgentSettingsError::OutputBudgetExceedsTotal
        ))
    ));
}

fn settings_with(agent: AgentSettings) -> HarnessSettings {
    HarnessSettings {
        agent,
        ..HarnessSettings::default()
    }
}

async fn execute_turn(
    prefix: &str,
    responses: Vec<ChatResponse>,
    agent: AgentSettings,
) -> (
    Repositories,
    String,
    oc_protocol::RpcResponse,
    Arc<MockProvider>,
) {
    let root = temp_root(prefix);
    let (repositories, session_id) = setup_session(&root).await;
    let claim = repositories
        .controllers
        .claim_controller(&session_id, "client-a")
        .await
        .expect("申请 controller");
    let lease_epoch = claim.controller.expect("租约").lease_epoch;
    let provider = Arc::new(MockProvider::new(responses));
    let service = CoreService::with_provider_and_settings(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "0.1.0",
        provider.clone() as Arc<dyn ChatProvider>,
        settings_with(agent),
    )
    .expect("创建服务");
    let mut state = initialized_state(&service).await;
    let response = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(2),
                methods::TURN_START,
                &TurnStartParams {
                    attachments: Vec::new(),
                    session_id: session_id.clone(),
                    client_id: "client-a".to_owned(),
                    lease_epoch,
                    prompt: "执行任务".to_owned(),
                },
            )
            .expect("turn.start"),
        )
        .await;
    (repositories, session_id, response, provider)
}

async fn assert_budget_failure(
    prefix: &str,
    response: ChatResponse,
    agent: AgentSettings,
    expected_code: &str,
) -> Repositories {
    let (repositories, session_id, rpc_response, provider) =
        execute_turn(prefix, vec![response], agent).await;
    assert!(rpc_response.error.is_some(), "预算超限必须返回 RPC 错误");
    assert_eq!(provider.recorded_requests().len(), 1);
    let events = repositories
        .events
        .list_events(&session_id, 0, 100)
        .await
        .expect("读取事件");
    assert!(events.events.iter().any(|event| {
        event.kind == EventKind::TurnFailed && event.payload["reason"] == expected_code
    }));
    let ledger = repositories
        .model_calls
        .list_by_session(&session_id)
        .await
        .expect("读取账单");
    assert_eq!(ledger.len(), 1, "已消费的模型调用必须落账");
    repositories
}

#[tokio::test]
async fn driver_rejects_tool_batch_before_any_tool_executes() {
    let response = ChatResponse {
        content: Some(String::new()),
        tool_calls: vec![
            ProviderToolCall {
                id: "call_1".to_owned(),
                name: "read_file".to_owned(),
                arguments: r#"{"path":"a.txt"}"#.to_owned(),
            },
            ProviderToolCall {
                id: "call_2".to_owned(),
                name: "read_file".to_owned(),
                arguments: r#"{"path":"b.txt"}"#.to_owned(),
            },
        ],
        ..ChatResponse::default()
    };
    let root = temp_root("opencreative-budget-tools");
    let (repositories, session_id) = setup_session(&root).await;
    let claim = repositories
        .controllers
        .claim_controller(&session_id, "client-a")
        .await
        .expect("申请 controller");
    let lease_epoch = claim.controller.expect("租约").lease_epoch;
    let provider = Arc::new(MockProvider::new(vec![response]));
    let service = CoreService::with_provider_and_settings(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "0.1.0",
        provider as Arc<dyn ChatProvider>,
        settings_with(AgentSettings {
            max_tool_calls: 1,
            ..AgentSettings::default()
        }),
    )
    .expect("创建服务");
    let mut state = initialized_state(&service).await;
    let rpc = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(2),
                methods::TURN_START,
                &TurnStartParams {
                    attachments: Vec::new(),
                    session_id: session_id.clone(),
                    client_id: "client-a".to_owned(),
                    lease_epoch,
                    prompt: "读取两个文件".to_owned(),
                },
            )
            .expect("turn.start"),
        )
        .await;
    assert!(rpc.error.is_some());
    let events = repositories
        .events
        .list_events(&session_id, 0, 100)
        .await
        .expect("读取事件");
    assert!(events.events.iter().any(|event| {
        event.kind == EventKind::TurnFailed && event.payload["reason"] == "tool_budget_exhausted"
    }));
    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息");
    let tool_messages: Vec<_> = messages
        .iter()
        .filter(|message| message.role == MessageRole::Tool)
        .collect();
    assert_eq!(
        tool_messages.len(),
        2,
        "预算拒绝前已持久化的两个工具调用必须补齐配对结果"
    );
    assert!(
        tool_messages
            .iter()
            .all(|message| message.content.contains("未执行")),
        "未进入执行批次的调用只能返回 not_started 合成结果"
    );
    let completed_statuses: Vec<_> = events
        .events
        .iter()
        .filter(|event| event.kind == EventKind::ToolCallCompleted)
        .map(|event| event.payload["status"].clone())
        .collect();
    assert_eq!(
        completed_statuses,
        vec![json!("not_started"), json!("not_started")],
        "被预算拒绝的工具调用不得标记为已执行"
    );
}

#[tokio::test]
async fn token_budget_failure_is_recorded_after_model_usage() {
    let repositories = assert_budget_failure(
        "opencreative-budget-token",
        ChatResponse {
            content: Some("完成".to_owned()),
            usage: TokenUsage {
                input_tokens: 80,
                output_tokens: 30,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
            },
            ..ChatResponse::default()
        },
        AgentSettings {
            max_total_tokens: 100,
            max_output_tokens: 100,
            ..AgentSettings::default()
        },
        "token_budget_exhausted",
    )
    .await;
    let summary = repositories
        .model_calls
        .summary(Default::default())
        .await
        .expect("汇总账单");
    assert_eq!(summary.input_tokens, 80);
    assert_eq!(summary.output_tokens, 30);
}

#[tokio::test]
async fn output_budget_failure_is_recorded_after_model_usage() {
    assert_budget_failure(
        "opencreative-budget-output",
        ChatResponse {
            content: Some("完成".to_owned()),
            usage: TokenUsage {
                input_tokens: 10,
                output_tokens: 11,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
            },
            ..ChatResponse::default()
        },
        AgentSettings {
            max_total_tokens: 1_000,
            max_output_tokens: 10,
            ..AgentSettings::default()
        },
        "output_budget_exhausted",
    )
    .await;
}

#[tokio::test]
async fn cost_budget_failure_is_recorded_after_model_usage() {
    assert_budget_failure(
        "opencreative-budget-cost",
        ChatResponse {
            content: Some("完成".to_owned()),
            usage: TokenUsage {
                input_tokens: 1_000,
                output_tokens: 500,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
            },
            ..ChatResponse::default()
        },
        AgentSettings {
            max_cost_micros: 100,
            ..AgentSettings::default()
        },
        "cost_budget_exhausted",
    )
    .await;
}
