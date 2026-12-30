//! 会话目标（Goal）集成测试共享夹具：Harness 装配、请求文本提取、RPC 调用与事件读取。

#![allow(dead_code)]

use std::sync::Arc;

use oc_core::harness::{
    AutoApprovalGateway, ChatProvider, ChatRequest, ChatResponse, ChatRole, Harness,
    HarnessSettings, MockProvider, TokenUsage,
};
use oc_core::{ConnectionState, CoreService, Repositories};
use oc_protocol::{ApprovalDecision, EventKind, GoalResult, RequestId, RpcRequest, RpcResponse};
use serde_json::Value;

/// 构造模型用量。
pub fn usage(input_tokens: u64, output_tokens: u64) -> TokenUsage {
    TokenUsage {
        input_tokens,
        output_tokens,
        cache_read_tokens: 0,
        cache_write_tokens: 0,
    }
}

/// 为脚本化响应附加 token 用量。
pub fn with_usage(
    mut response: ChatResponse,
    input_tokens: u64,
    output_tokens: u64,
) -> ChatResponse {
    response.usage = usage(input_tokens, output_tokens);
    response
}

/// 使用脚本化 Provider 与自定义设置装配 Harness。
pub fn build_harness(
    repositories: &Repositories,
    provider: Arc<MockProvider>,
    settings: HarnessSettings,
) -> Harness {
    let provider_dyn: Arc<dyn ChatProvider> = provider;
    Harness::new(
        repositories,
        provider_dyn,
        settings,
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness")
}

/// 判断模型请求是否声明了指定工具。
pub fn has_tool(request: &ChatRequest, name: &str) -> bool {
    request.tools.iter().any(|tool| tool.name == name)
}

/// 拼接请求中全部 system 消息文本。
pub fn system_text(request: &ChatRequest) -> String {
    request
        .messages
        .iter()
        .filter(|message| message.role == ChatRole::System)
        .filter_map(|message| message.text())
        .collect::<Vec<_>>()
        .join("\n")
}

/// 拼接请求中全部 user 消息文本。
pub fn user_text(request: &ChatRequest) -> String {
    request
        .messages
        .iter()
        .filter(|message| message.role == ChatRole::User)
        .filter_map(|message| message.text())
        .collect::<Vec<_>>()
        .join("\n")
}

/// 拼接请求中全部 tool 结果消息文本。
pub fn tool_text(request: &ChatRequest) -> String {
    request
        .messages
        .iter()
        .filter(|message| message.role == ChatRole::Tool)
        .filter_map(|message| message.text())
        .collect::<Vec<_>>()
        .join("\n")
}

/// 读取会话全部事件类型。
pub async fn event_kinds(repositories: &Repositories, session_id: &str) -> Vec<EventKind> {
    repositories
        .events
        .list_events(session_id, 0, 500)
        .await
        .expect("读取事件")
        .events
        .into_iter()
        .map(|event| event.kind)
        .collect()
}

/// 通过 JSON-RPC 调用 Core。
pub async fn call_rpc(
    service: &CoreService,
    state: &mut ConnectionState,
    id: i64,
    method: &str,
    params: Value,
) -> RpcResponse {
    service
        .handle(
            state,
            RpcRequest::from_params(RequestId::Integer(id), method, &params).expect("构造 RPC"),
        )
        .await
}

/// 从 RPC 响应解析目标结果（失败断言）。
pub fn decode_goal(response: RpcResponse) -> GoalResult {
    assert!(response.error.is_none(), "RPC 应成功：{:?}", response.error);
    serde_json::from_value(response.result.expect("结果载荷")).expect("解析 GoalResult")
}

/// 为指定客户端申请 controller 租约并返回 epoch。
pub async fn claim(repositories: &Repositories, session_id: &str, client: &str) -> u64 {
    repositories
        .controllers
        .claim_controller(session_id, client)
        .await
        .expect("申请 controller")
        .controller
        .expect("controller 租约")
        .lease_epoch
}
