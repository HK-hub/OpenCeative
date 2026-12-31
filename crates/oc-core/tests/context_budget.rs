//! 上下文预算与精确 token 计数接线测试。

mod common;

use std::sync::Arc;

use common::overflow_support::{claim_epoch, recovery_settings, seed_old_history};
use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::CoreService;
use oc_core::harness::{
    CancelToken, ChatProvider, ChatRequest, ChatResponse, MockProvider, ProviderFuture,
    ProviderStream, TokenCount, TokenCountSource,
};
use oc_protocol::{
    RequestId, RpcRequest, TurnResultStatus, TurnStartParams, TurnStartResult, methods,
};

struct ExactCountingProvider {
    inner: Arc<MockProvider>,
    input_tokens: u64,
    fail_count: bool,
}

impl ChatProvider for ExactCountingProvider {
    fn capabilities(&self, model: &str) -> oc_core::harness::ModelCapabilities {
        self.inner.capabilities(model)
    }

    fn count_tokens(
        &self,
        _request: ChatRequest,
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<TokenCount, oc_core::harness::ProviderError>> {
        Box::pin(async move {
            if *cancel.borrow() {
                return Err(oc_core::harness::ProviderError::Cancelled);
            }
            if self.fail_count {
                return Err(oc_core::harness::ProviderError::Protocol(
                    "count unavailable".to_owned(),
                ));
            }
            Ok(TokenCount {
                input_tokens: self.input_tokens,
                source: TokenCountSource::ProviderApi,
            })
        })
    }

    fn stream(
        &self,
        request: ChatRequest,
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<ProviderStream, oc_core::harness::ProviderError>> {
        self.inner.stream(request, cancel)
    }
}

async fn run_turn(service: &CoreService, session_id: &str, lease_epoch: u64) -> TurnStartResult {
    let mut state = initialized_state(service).await;
    let response = service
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
                    prompt: "继续".to_owned(),
                },
            )
            .expect("构造 turn.start"),
        )
        .await;
    serde_json::from_value(response.result.expect("turn.start 成功")).expect("解析 turn")
}

#[tokio::test]
async fn exact_count_triggers_budget_compaction_before_model_request() {
    let root = temp_root("opencreative-context-budget");
    let (repositories, session_id) = setup_session(&root).await;
    let lease_epoch = claim_epoch(&repositories, &session_id).await;
    seed_old_history(&repositories, &session_id).await;
    let inner = Arc::new(MockProvider::new(vec![
        ChatResponse {
            content: Some("历史摘要".to_owned()),
            ..ChatResponse::default()
        },
        ChatResponse {
            content: Some("完成".to_owned()),
            ..ChatResponse::default()
        },
    ]));
    let provider = Arc::new(ExactCountingProvider {
        inner,
        input_tokens: 200_000,
        fail_count: false,
    });
    let settings = recovery_settings(true);
    let settings = oc_core::harness::HarnessSettings {
        exact_token_counting: true,
        background_compaction: false,
        ..settings
    };
    let service = CoreService::with_provider_and_settings(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "0.1.0",
        provider as Arc<dyn ChatProvider>,
        settings,
    )
    .expect("创建 CoreService");

    let result = run_turn(&service, &session_id, lease_epoch).await;
    assert_eq!(result.status, TurnResultStatus::Completed);
    assert_eq!(result.final_response, "完成");
    assert!(
        repositories
            .compactions
            .latest_compaction(&session_id)
            .await
            .expect("读取压缩记录")
            .is_some(),
        "精确计数超过预算时应先压缩"
    );
}

#[tokio::test]
async fn exact_count_failure_falls_back_to_estimator() {
    let root = temp_root("opencreative-context-budget-fallback");
    let (repositories, session_id) = setup_session(&root).await;
    let lease_epoch = claim_epoch(&repositories, &session_id).await;
    let inner = Arc::new(MockProvider::new(vec![ChatResponse {
        content: Some("完成".to_owned()),
        ..ChatResponse::default()
    }]));
    let provider = Arc::new(ExactCountingProvider {
        inner,
        input_tokens: 999_999,
        fail_count: true,
    });
    let settings = oc_core::harness::HarnessSettings {
        exact_token_counting: true,
        ..recovery_settings(true)
    };
    let service = CoreService::with_provider_and_settings(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "0.1.0",
        provider as Arc<dyn ChatProvider>,
        settings,
    )
    .expect("创建 CoreService");

    let result = run_turn(&service, &session_id, lease_epoch).await;
    assert_eq!(result.status, TurnResultStatus::Completed);
    assert_eq!(result.final_response, "完成");
    assert!(
        repositories
            .compactions
            .latest_compaction(&session_id)
            .await
            .expect("读取压缩记录")
            .is_none(),
        "精确计数失败应回退估算而非伪造超限"
    );
}
