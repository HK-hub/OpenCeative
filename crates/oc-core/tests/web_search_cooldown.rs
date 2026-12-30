//! Web 搜索 auto 路由测试：provider 失败冷却与同源重试。

mod common;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use oc_core::harness::ManualClock;
use oc_core::harness::web::{
    CompositeWebSearchBackend, WebFuture, WebSearchAutoRequest, WebSearchAutoStrategy,
    WebSearchBackend, WebSearchError, WebSearchProvider, WebSearchProviderId, WebSearchRequest,
    WebSearchResponse, WebSearchTarget,
};
use tokio::sync::watch;

struct ScriptedProvider {
    id: WebSearchProviderId,
    script: Mutex<VecDeque<Result<WebSearchResponse, WebSearchError>>>,
    calls: AtomicUsize,
}

impl ScriptedProvider {
    fn new(
        id: WebSearchProviderId,
        script: Vec<Result<WebSearchResponse, WebSearchError>>,
    ) -> Arc<Self> {
        Arc::new(Self {
            id,
            script: Mutex::new(script.into()),
            calls: AtomicUsize::new(0),
        })
    }

    fn ok(id: WebSearchProviderId) -> Result<WebSearchResponse, WebSearchError> {
        Ok(WebSearchResponse {
            provider: id.as_str().to_owned(),
            query: "rust agent".to_owned(),
            results: Vec::new(),
            truncated: false,
        })
    }

    fn push(&self, result: Result<WebSearchResponse, WebSearchError>) {
        self.script
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(result);
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl WebSearchProvider for ScriptedProvider {
    fn id(&self) -> WebSearchProviderId {
        self.id
    }

    fn search(
        &self,
        _request: WebSearchRequest,
        _cancel: watch::Receiver<bool>,
    ) -> WebFuture<'_, Result<WebSearchResponse, WebSearchError>> {
        Box::pin(async move {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.script
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .pop_front()
                .unwrap_or_else(|| Err(WebSearchError::Protocol("脚本已耗尽".to_owned())))
        })
    }
}

fn target(id: WebSearchProviderId) -> WebSearchTarget {
    WebSearchTarget {
        provider: id.as_str().to_owned(),
        endpoint: format!("https://{}.example/search", id.as_str()),
        credential_ref: None,
    }
}

fn auto_request(
    targets: Vec<WebSearchTarget>,
    cooldown_ms: u64,
    max_retries: u32,
) -> WebSearchRequest {
    WebSearchRequest {
        provider: "auto".to_owned(),
        query: "rust agent".to_owned(),
        max_results: 2,
        endpoint: String::new(),
        credential_ref: None,
        timeout_ms: 5_000,
        user_agent: "OpenCreative-Test".to_owned(),
        auto: Some(WebSearchAutoRequest {
            strategy: WebSearchAutoStrategy::Ordered,
            targets,
            cooldown_ms,
            max_retries,
        }),
    }
}

fn backend(
    providers: Vec<Arc<ScriptedProvider>>,
    clock: Arc<ManualClock>,
) -> CompositeWebSearchBackend {
    let providers: Vec<Arc<dyn WebSearchProvider>> = providers
        .into_iter()
        .map(|provider| provider as Arc<dyn WebSearchProvider>)
        .collect();
    CompositeWebSearchBackend::from_providers_with_clock(providers, clock).expect("构造路由")
}

#[tokio::test]
async fn failed_provider_is_skipped_during_cooldown_then_retried() {
    let clock = Arc::new(ManualClock::new(1_000));
    let a = ScriptedProvider::new(
        WebSearchProviderId::DuckDuckGo,
        vec![Err(WebSearchError::Request("A 暂时失败".to_owned()))],
    );
    let b = ScriptedProvider::new(
        WebSearchProviderId::Brave,
        vec![ScriptedProvider::ok(WebSearchProviderId::Brave)],
    );
    let route = backend(vec![Arc::clone(&a), Arc::clone(&b)], Arc::clone(&clock));
    let request = auto_request(
        vec![
            target(WebSearchProviderId::DuckDuckGo),
            target(WebSearchProviderId::Brave),
        ],
        1_000,
        0,
    );
    let first = route
        .search(request.clone(), watch::channel(false).1)
        .await
        .expect("回退到 B 成功");
    assert_eq!(first.provider, "brave");
    assert_eq!(a.calls(), 1);
    assert_eq!(b.calls(), 1);

    b.push(ScriptedProvider::ok(WebSearchProviderId::Brave));
    let second = route
        .search(request.clone(), watch::channel(false).1)
        .await
        .expect("冷却期内跳过 A");
    assert_eq!(second.provider, "brave");
    assert_eq!(a.calls(), 1, "A 在冷却期内不应被重试");
    assert_eq!(b.calls(), 2);

    clock.advance_ms(1_000);
    a.push(ScriptedProvider::ok(WebSearchProviderId::DuckDuckGo));
    let third = route
        .search(request, watch::channel(false).1)
        .await
        .expect("冷却结束后恢复 A");
    assert_eq!(third.provider, "duckduckgo");
    assert_eq!(a.calls(), 2);
    assert_eq!(b.calls(), 2);
}

#[tokio::test]
async fn transient_failure_retries_same_provider_before_fallback() {
    let clock = Arc::new(ManualClock::new(1_000));
    let a = ScriptedProvider::new(
        WebSearchProviderId::DuckDuckGo,
        vec![
            Err(WebSearchError::Request("第一次失败".to_owned())),
            ScriptedProvider::ok(WebSearchProviderId::DuckDuckGo),
        ],
    );
    let b = ScriptedProvider::new(
        WebSearchProviderId::Brave,
        vec![ScriptedProvider::ok(WebSearchProviderId::Brave)],
    );
    let route = backend(vec![Arc::clone(&a), Arc::clone(&b)], clock);
    let request = auto_request(
        vec![
            target(WebSearchProviderId::DuckDuckGo),
            target(WebSearchProviderId::Brave),
        ],
        1_000,
        1,
    );
    let response = route
        .search(request, watch::channel(false).1)
        .await
        .expect("同源重试成功");
    assert_eq!(response.provider, "duckduckgo");
    assert_eq!(a.calls(), 2, "A 应重试一次后成功");
    assert_eq!(b.calls(), 0, "A 成功时不应回退 B");
}

#[tokio::test]
async fn all_cooled_candidates_fall_back_to_soft_cooldown() {
    let clock = Arc::new(ManualClock::new(1_000));
    let a = ScriptedProvider::new(
        WebSearchProviderId::DuckDuckGo,
        vec![
            Err(WebSearchError::Request("首次失败".to_owned())),
            ScriptedProvider::ok(WebSearchProviderId::DuckDuckGo),
        ],
    );
    let route = backend(vec![Arc::clone(&a)], clock);
    let request = auto_request(vec![target(WebSearchProviderId::DuckDuckGo)], 10_000, 0);
    assert!(
        route
            .search(request.clone(), watch::channel(false).1)
            .await
            .is_err()
    );
    let response = route
        .search(request, watch::channel(false).1)
        .await
        .expect("全部候选冷却时仍应尝试并恢复");
    assert_eq!(response.provider, "duckduckgo");
    assert_eq!(a.calls(), 2);
}
