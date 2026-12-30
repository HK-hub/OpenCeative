//! 多搜索引擎路由：按请求 provider 分发给已注册的 `WebSearchProvider`。

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use reqwest::Client;
use uuid::Uuid;

use crate::harness::clock::{Clock, SystemClock};
use crate::harness::credentials::{CompositeCredentialProvider, CredentialProvider};
use crate::harness::execution::CancelToken;

use super::super::ports::WebSearchBackend;
use super::super::types::{
    WebFuture, WebSearchAutoStrategy, WebSearchError, WebSearchRequest, WebSearchResponse,
    WebSearchTarget,
};
use super::brave::BraveSearchProvider;
use super::duckduckgo::DuckDuckGoSearchProvider;
use super::exa::ExaSearchProvider;
use super::firecrawl::FirecrawlSearchProvider;
use super::http::SearchHttp;
use super::ids::WebSearchProviderId;
use super::perplexity::PerplexitySearchProvider;
use super::provider::{WebSearchProvider, WebSearchProviderInfo};
use super::tavily::TavilySearchProvider;

/// 组合搜索后端：持有内置/自定义 provider 并按 provider id 路由。
pub struct CompositeWebSearchBackend {
    providers: BTreeMap<WebSearchProviderId, Arc<dyn WebSearchProvider>>,
    round_robin: AtomicUsize,
    clock: Arc<dyn Clock>,
    cooldowns: Mutex<BTreeMap<WebSearchProviderId, u64>>,
}

impl Default for CompositeWebSearchBackend {
    fn default() -> Self {
        Self::builtin()
    }
}

impl CompositeWebSearchBackend {
    /// 使用默认安全客户端与组合凭据提供者装配全部内置搜索 provider。
    pub fn builtin() -> Self {
        Self::builtin_with_http(
            Arc::new(CompositeCredentialProvider::builtin()),
            SearchHttp::builtin(),
        )
    }

    /// 使用外部客户端装配全部内置 provider（测试或显式代理场景）。
    pub fn builtin_with_client(credentials: Arc<dyn CredentialProvider>, client: Client) -> Self {
        Self::builtin_with_http(credentials, SearchHttp::from_client(client))
    }

    fn builtin_with_http(credentials: Arc<dyn CredentialProvider>, http: SearchHttp) -> Self {
        let providers: Vec<Arc<dyn WebSearchProvider>> = vec![
            Arc::new(DuckDuckGoSearchProvider::with_http(http.clone())),
            Arc::new(BraveSearchProvider::with_http(
                Arc::clone(&credentials),
                http.clone(),
            )),
            Arc::new(TavilySearchProvider::with_http(
                Arc::clone(&credentials),
                http.clone(),
            )),
            Arc::new(ExaSearchProvider::with_http(
                Arc::clone(&credentials),
                http.clone(),
            )),
            Arc::new(FirecrawlSearchProvider::with_http(
                Arc::clone(&credentials),
                http.clone(),
            )),
            Arc::new(PerplexitySearchProvider::with_http(credentials, http)),
        ];
        let providers = providers
            .into_iter()
            .map(|provider| (provider.id(), provider))
            .collect();
        Self {
            providers,
            round_robin: AtomicUsize::new(0),
            clock: Arc::new(SystemClock),
            cooldowns: Mutex::new(BTreeMap::new()),
        }
    }

    /// 从显式 provider 列表构造路由；重复 id 返回 `DuplicateProvider`。
    pub fn from_providers<I>(providers: I) -> Result<Self, WebSearchError>
    where
        I: IntoIterator<Item = Arc<dyn WebSearchProvider>>,
    {
        Self::from_providers_with_clock(providers, Arc::new(SystemClock))
    }

    /// 使用显式时钟构造路由（测试或自定义时钟场景）。
    pub fn from_providers_with_clock<I>(
        providers: I,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, WebSearchError>
    where
        I: IntoIterator<Item = Arc<dyn WebSearchProvider>>,
    {
        let mut registered = BTreeMap::new();
        for provider in providers {
            let id = provider.id();
            if registered.insert(id, provider).is_some() {
                return Err(WebSearchError::DuplicateProvider(id.as_str().to_owned()));
            }
        }
        Ok(Self {
            providers: registered,
            round_robin: AtomicUsize::new(0),
            clock,
            cooldowns: Mutex::new(BTreeMap::new()),
        })
    }

    /// 列出当前注册的 provider 元数据（按稳定 id 排序）。
    pub fn providers(&self) -> Vec<WebSearchProviderInfo> {
        self.providers
            .keys()
            .copied()
            .map(WebSearchProviderInfo::from)
            .collect()
    }

    async fn search_auto(
        &self,
        request: WebSearchRequest,
        cancel: CancelToken,
    ) -> Result<WebSearchResponse, WebSearchError> {
        let auto = request.auto.as_ref().ok_or_else(|| {
            WebSearchError::InvalidRequest("auto 模式缺少候选 provider 配置".to_owned())
        })?;
        let mut candidates: Vec<(
            WebSearchProviderId,
            Arc<dyn WebSearchProvider>,
            WebSearchTarget,
        )> = Vec::new();
        for target in &auto.targets {
            let Some(id) = WebSearchProviderId::parse(&target.provider) else {
                continue;
            };
            let Some(provider) = self.providers.get(&id) else {
                continue;
            };
            if provider.is_available(&request_for_target(&request, target)) {
                candidates.push((id, Arc::clone(provider), target.clone()));
            }
        }
        if candidates.is_empty() {
            return Err(WebSearchError::NoAvailableProvider);
        }
        let now = self.clock.now_ms();
        let mut usable: Vec<_> = candidates
            .iter()
            .filter(|(id, _, _)| !self.is_cooling(*id, now))
            .cloned()
            .collect();
        if usable.is_empty() {
            // 所有候选都处于冷却时退化为软冷却：仍按原候选顺序尝试，避免完全不可用。
            usable = candidates;
        }
        let start = match auto.strategy {
            WebSearchAutoStrategy::Ordered => 0,
            WebSearchAutoStrategy::RoundRobin => self.round_robin.fetch_add(1, Ordering::Relaxed),
            WebSearchAutoStrategy::Random => random_start(usable.len()),
        } % usable.len();
        usable.rotate_left(start);
        run_candidates(&request, usable, cancel, self).await
    }

    fn is_cooling(&self, id: WebSearchProviderId, now_ms: u64) -> bool {
        self.cooldowns
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&id)
            .is_some_and(|until| *until > now_ms)
    }

    fn record_cooldown(&self, id: WebSearchProviderId, cooldown_ms: u64) {
        if cooldown_ms == 0 {
            return;
        }
        let until = self.clock.now_ms().saturating_add(cooldown_ms);
        self.cooldowns
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(id, until);
    }

    fn clear_cooldown(&self, id: WebSearchProviderId) {
        self.cooldowns
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&id);
    }
}

impl WebSearchBackend for CompositeWebSearchBackend {
    fn search(
        &self,
        request: WebSearchRequest,
        cancel: CancelToken,
    ) -> WebFuture<'_, Result<WebSearchResponse, WebSearchError>> {
        Box::pin(async move {
            if request.provider.eq_ignore_ascii_case("auto") {
                return self.search_auto(request, cancel).await;
            }
            let Some(id) = WebSearchProviderId::parse(&request.provider) else {
                return Err(WebSearchError::UnsupportedProvider(
                    request.provider.clone(),
                ));
            };
            let Some(provider) = self.providers.get(&id) else {
                return Err(WebSearchError::UnsupportedProvider(
                    request.provider.clone(),
                ));
            };
            provider.search(request, cancel).await
        })
    }
}

async fn run_candidates(
    request: &WebSearchRequest,
    candidates: Vec<(
        WebSearchProviderId,
        Arc<dyn WebSearchProvider>,
        WebSearchTarget,
    )>,
    cancel: CancelToken,
    backend: &CompositeWebSearchBackend,
) -> Result<WebSearchResponse, WebSearchError> {
    let deadline = tokio::time::Instant::now() + Duration::from_millis(request.timeout_ms.max(1));
    let total = candidates.len();
    let (cooldown_ms, max_retries) = request
        .auto
        .as_ref()
        .map_or((0, 0), |auto| (auto.cooldown_ms, auto.max_retries));
    let mut failures = Vec::with_capacity(total);
    let mut last_error = None;
    for (id, provider, target) in candidates {
        let attempts = max_retries.saturating_add(1);
        for attempt in 0..attempts {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                failures.push(format!("{id}: 搜索总超时已耗尽"));
                break;
            }
            let mut attempt_request = request_for_target(request, &target);
            attempt_request.timeout_ms = u64::try_from(remaining.as_millis())
                .unwrap_or(u64::MAX)
                .max(1);
            match provider.search(attempt_request, cancel.clone()).await {
                Ok(response) => {
                    backend.clear_cooldown(id);
                    return Ok(response);
                }
                Err(WebSearchError::Cancelled) => return Err(WebSearchError::Cancelled),
                Err(WebSearchError::Timeout) => return Err(WebSearchError::Timeout),
                Err(error) => {
                    let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
                    if attempt + 1 < attempts && !remaining.is_zero() {
                        continue;
                    }
                    backend.record_cooldown(id, cooldown_ms);
                    failures.push(format!("{id}: {error}"));
                    last_error = Some(error);
                    break;
                }
            }
        }
        if deadline
            .saturating_duration_since(tokio::time::Instant::now())
            .is_zero()
        {
            break;
        }
    }
    if total == 1
        && let Some(error) = last_error
    {
        return Err(error);
    }
    if failures.is_empty() {
        return Err(WebSearchError::NoAvailableProvider);
    }
    Err(WebSearchError::AllProvidersFailed {
        details: failures.join("; "),
    })
}

fn request_for_target(base: &WebSearchRequest, target: &WebSearchTarget) -> WebSearchRequest {
    WebSearchRequest {
        provider: target.provider.clone(),
        query: base.query.clone(),
        max_results: base.max_results,
        endpoint: target.endpoint.clone(),
        credential_ref: target.credential_ref.clone(),
        timeout_ms: base.timeout_ms,
        user_agent: base.user_agent.clone(),
        auto: None,
    }
}

fn random_start(len: usize) -> usize {
    if len <= 1 {
        return 0;
    }
    usize::try_from(Uuid::new_v4().as_u128() % len as u128).unwrap_or(0)
}
