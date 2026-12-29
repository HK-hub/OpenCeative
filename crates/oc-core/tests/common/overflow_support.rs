//! 上下文溢出恢复测试共享夹具：设置、历史、Provider 脚本与 RPC 辅助。

use std::sync::Arc;

use oc_core::CoreService;
use oc_core::domain::models::MessageDraft;
use oc_core::harness::{ChatProvider, ChatResponse, HarnessSettings, MockProvider, TokenUsage};
use oc_protocol::{
    EventKind, MessageRole, RequestId, RpcRequest, RpcResponse, TurnStartParams, methods,
};

use super::{TEST_AUTH_TOKEN, initialized_state};

/// 构造带 usage 的脚本化模型响应。
pub fn response_with_usage(content: &str, input_tokens: u64, output_tokens: u64) -> ChatResponse {
    ChatResponse {
        content: Some(content.to_owned()),
        reasoning: Vec::new(),
        tool_calls: Vec::new(),
        usage: TokenUsage {
            input_tokens,
            output_tokens,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
        },
        structured_output: None,
        finish_reason: None,
    }
}

/// 构造不会触发前置阈值压缩的恢复测试设置。
pub fn recovery_settings(auto_compact: bool) -> HarnessSettings {
    HarnessSettings {
        auto_compact,
        context_window_tokens: 1_000_000,
        reserve_tokens: 1_000,
        keep_recent_tokens: 40,
        max_compaction_input_chars: 8_000,
        ..HarnessSettings::default()
    }
}

/// 写入足够长且可被压缩的旧历史，保留两条近期消息。
pub async fn seed_old_history(repositories: &oc_core::Repositories, session_id: &str) {
    let old = "旧".repeat(600);
    for (role, content) in [
        (MessageRole::User, format!("旧问题：{old}")),
        (MessageRole::Assistant, format!("旧回答：{old}")),
        (MessageRole::User, "保留问题".to_owned()),
        (MessageRole::Assistant, "保留回答".to_owned()),
    ] {
        repositories
            .messages
            .append_message(MessageDraft::text(session_id, role, content))
            .await
            .expect("写入历史消息");
    }
}

/// 申请 controller 租约并返回 epoch。
pub async fn claim_epoch(repositories: &oc_core::Repositories, session_id: &str) -> u64 {
    repositories
        .controllers
        .claim_controller(session_id, "client-a")
        .await
        .expect("申请 controller")
        .controller
        .expect("controller 租约")
        .lease_epoch
}

/// 通过 RPC 启动 turn 并返回原始响应。
pub async fn start_turn_rpc(
    service: &CoreService,
    session_id: &str,
    lease_epoch: u64,
    prompt: &str,
) -> RpcResponse {
    let mut state = initialized_state(service).await;
    service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(2),
                methods::TURN_START,
                &TurnStartParams {
                    attachments: Vec::new(),
                    session_id: session_id.to_owned(),
                    client_id: "client-a".to_owned(),
                    lease_epoch,
                    prompt: prompt.to_owned(),
                },
            )
            .expect("构造 turn.start"),
        )
        .await
}

/// 返回最近一次 `TurnFailed` 事件的稳定失败原因。
pub async fn last_turn_failure_reason(
    repositories: &oc_core::Repositories,
    session_id: &str,
) -> Option<String> {
    let events = repositories
        .events
        .list_events(session_id, 0, 100)
        .await
        .expect("读取事件");
    events
        .events
        .iter()
        .rev()
        .find(|event| event.kind == EventKind::TurnFailed)
        .and_then(|event| event.payload["reason"].as_str().map(str::to_owned))
}

/// 构造“溢出 → 摘要 → 成功重试”的脚本化 Provider。
pub fn scripted_recovery_provider() -> Arc<MockProvider> {
    let provider = Arc::new(MockProvider::default());
    provider.push_error(oc_core::harness::ProviderError::ContextOverflow(
        "prompt is too long".to_owned(),
    ));
    provider.push_response(response_with_usage("历史摘要", 200, 100));
    provider.push_response(response_with_usage("恢复完成", 300, 50));
    provider
}

/// 使用给定 Provider 与设置创建 `CoreService`。
pub fn service_with_provider(
    repositories: oc_core::Repositories,
    provider: Arc<dyn ChatProvider>,
    settings: HarnessSettings,
) -> CoreService {
    CoreService::with_provider_and_settings(
        repositories,
        TEST_AUTH_TOKEN,
        "0.1.0",
        provider,
        settings,
    )
    .expect("创建 CoreService")
}
