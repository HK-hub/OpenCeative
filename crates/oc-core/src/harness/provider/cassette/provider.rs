//! Cassette 录制/回放 `ChatProvider` 装饰器。

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use futures_util::StreamExt;
use tokio::sync::Mutex as AsyncMutex;

use crate::harness::execution::CancelToken;

use super::canonical::{CassetteRequestCanonicalizer, IdentityCanonicalizer};
use super::error::CassetteError;
use super::store::CassetteStore;
use super::types::{Cassette, CassetteId, CassetteInteraction, CassetteOutcome};
use crate::harness::provider::{
    ChatProvider, ChatRequest, ModelCapabilities, ProviderError, ProviderFuture, ProviderStream,
    TokenCount, default_capabilities,
};

/// 录制或回放模型调用的 Provider 装饰器。
pub struct CassetteProvider {
    canonicalizer: Arc<dyn CassetteRequestCanonicalizer>,
    state: CassetteState,
}

enum CassetteState {
    Replay {
        id: CassetteId,
        cursor: Mutex<ReplayCursor>,
    },
    Record(RecordState),
}

struct ReplayCursor {
    interactions: VecDeque<CassetteInteraction>,
    consumed: usize,
}

#[derive(Clone)]
struct RecordState {
    id: CassetteId,
    inner: Arc<dyn ChatProvider>,
    store: Arc<dyn CassetteStore>,
    interactions: Arc<AsyncMutex<Vec<CassetteInteraction>>>,
}

impl CassetteProvider {
    /// 从存储加载 Cassette 并创建严格顺序回放 Provider。
    pub async fn replay(
        store: Arc<dyn CassetteStore>,
        id: CassetteId,
    ) -> Result<Self, CassetteError> {
        Self::replay_with(store, id, Arc::new(IdentityCanonicalizer)).await
    }

    /// 使用请求规范化器从存储加载 Cassette 并创建回放 Provider。
    pub async fn replay_with(
        store: Arc<dyn CassetteStore>,
        id: CassetteId,
        canonicalizer: Arc<dyn CassetteRequestCanonicalizer>,
    ) -> Result<Self, CassetteError> {
        let cassette = store
            .load(&id)
            .await?
            .ok_or_else(|| CassetteError::NotFound(id.as_str().to_owned()))?;
        cassette.validate(&id)?;
        Ok(Self {
            canonicalizer,
            state: CassetteState::Replay {
                id,
                cursor: Mutex::new(ReplayCursor {
                    interactions: cassette.interactions.into(),
                    consumed: 0,
                }),
            },
        })
    }

    /// 包装真实 Provider，每次流结束后立即原子保存一条交互。
    pub fn record(
        store: Arc<dyn CassetteStore>,
        id: CassetteId,
        inner: Arc<dyn ChatProvider>,
    ) -> Self {
        Self::record_with(store, id, inner, Arc::new(IdentityCanonicalizer))
    }

    /// 使用请求规范化器包装真实 Provider，保存规范化后的请求。
    pub fn record_with(
        store: Arc<dyn CassetteStore>,
        id: CassetteId,
        inner: Arc<dyn ChatProvider>,
        canonicalizer: Arc<dyn CassetteRequestCanonicalizer>,
    ) -> Self {
        Self {
            canonicalizer,
            state: CassetteState::Record(RecordState {
                id,
                inner,
                store,
                interactions: Arc::new(AsyncMutex::new(Vec::new())),
            }),
        }
    }

    /// 返回回放尚未消费的交互数；录制模式返回 0。
    pub fn remaining(&self) -> usize {
        match &self.state {
            CassetteState::Replay { cursor, .. } => cursor
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .interactions
                .len(),
            CassetteState::Record(_) => 0,
        }
    }

    /// 断言回放已消费全部交互。
    pub fn verify_consumed(&self) -> Result<(), CassetteError> {
        let remaining = self.remaining();
        if remaining == 0 {
            Ok(())
        } else {
            Err(CassetteError::Unplayed(remaining))
        }
    }
}

impl ChatProvider for CassetteProvider {
    fn provider_name(&self) -> &str {
        "cassette"
    }

    fn count_tokens(
        &self,
        request: ChatRequest,
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<TokenCount, ProviderError>> {
        match &self.state {
            CassetteState::Record(state) => state.inner.count_tokens(request, cancel),
            CassetteState::Replay { .. } => Box::pin(async {
                Err(ProviderError::UnsupportedProtocol(
                    "回放模式未保存 token 计数".to_owned(),
                ))
            }),
        }
    }

    fn capabilities(&self, model: &str) -> ModelCapabilities {
        match &self.state {
            CassetteState::Replay { .. } => default_capabilities(model),
            CassetteState::Record(state) => state.inner.capabilities(model),
        }
    }

    fn is_configured(&self) -> bool {
        match &self.state {
            CassetteState::Replay { .. } => true,
            CassetteState::Record(state) => state.inner.is_configured(),
        }
    }

    fn stream(
        &self,
        request: ChatRequest,
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<ProviderStream, ProviderError>> {
        Box::pin(async move {
            match &self.state {
                CassetteState::Replay { id, cursor } => {
                    replay_stream(id, cursor, request, cancel, self.canonicalizer.as_ref())
                }
                CassetteState::Record(state) => {
                    record_stream(state.clone(), request, cancel, self.canonicalizer.as_ref()).await
                }
            }
        })
    }
}

fn replay_stream(
    id: &CassetteId,
    cursor: &Mutex<ReplayCursor>,
    request: ChatRequest,
    cancel: CancelToken,
    canonicalizer: &dyn CassetteRequestCanonicalizer,
) -> Result<ProviderStream, ProviderError> {
    if *cancel.borrow() {
        return Err(ProviderError::Cancelled);
    }
    let request = canonicalizer.canonicalize(request);
    let mut guard = cursor
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let index = guard.consumed;
    let Some(next) = guard.interactions.front() else {
        return Err(ProviderError::Cassette(
            CassetteError::Exhausted(id.to_string()).to_string(),
        ));
    };
    if canonicalizer.canonicalize(next.request.clone()) != request {
        return Err(ProviderError::Cassette(
            CassetteError::RequestMismatch {
                id: id.to_string(),
                index,
                expected_model: next.request.model.clone(),
                actual_model: request.model,
            }
            .to_string(),
        ));
    }
    let interaction = guard.interactions.pop_front().ok_or_else(|| {
        ProviderError::Cassette(CassetteError::Exhausted(id.to_string()).to_string())
    })?;
    guard.consumed = guard.consumed.saturating_add(1);
    drop(guard);
    match interaction.outcome {
        CassetteOutcome::Events { events } => {
            let stream = futures_util::stream::iter(events.into_iter().map(Ok));
            Ok(Box::pin(stream) as ProviderStream)
        }
        CassetteOutcome::Failure { error_kind } => Err(ProviderError::from_kind(error_kind)),
    }
}

async fn record_stream(
    state: RecordState,
    request: ChatRequest,
    cancel: CancelToken,
    canonicalizer: &dyn CassetteRequestCanonicalizer,
) -> Result<ProviderStream, ProviderError> {
    if *cancel.borrow() {
        return Err(ProviderError::Cancelled);
    }
    let stored_request = canonicalizer.canonicalize(request.clone());
    match state.inner.stream(request, cancel).await {
        Ok(stream) => Ok(recording_response_stream(state, stored_request, stream)),
        Err(error) => {
            persist_interaction(
                &state,
                CassetteInteraction {
                    request: stored_request,
                    outcome: CassetteOutcome::Failure {
                        error_kind: error.kind(),
                    },
                },
            )
            .await
            .map_err(|cassette_error| ProviderError::Cassette(cassette_error.to_string()))?;
            Err(error)
        }
    }
}

fn recording_response_stream(
    state: RecordState,
    request: ChatRequest,
    stream: ProviderStream,
) -> ProviderStream {
    struct RecordingState {
        state: RecordState,
        request: Option<ChatRequest>,
        events: Vec<crate::harness::provider::ProviderEvent>,
        stream: ProviderStream,
        finished: bool,
    }

    let initial = RecordingState {
        state,
        request: Some(request),
        events: Vec::new(),
        stream,
        finished: false,
    };
    let stream = futures_util::stream::unfold(initial, |mut current| async move {
        if current.finished {
            return None;
        }
        match current.stream.next().await {
            Some(Ok(event)) => {
                current.events.push(event.clone());
                Some((Ok(event), current))
            }
            Some(Err(error)) => {
                current.finished = true;
                let request = current.request.take()?;
                let interaction = CassetteInteraction {
                    request,
                    outcome: CassetteOutcome::Failure {
                        error_kind: error.kind(),
                    },
                };
                if let Err(cassette_error) = persist_interaction(&current.state, interaction).await
                {
                    return Some((
                        Err(ProviderError::Cassette(cassette_error.to_string())),
                        current,
                    ));
                }
                Some((Err(error), current))
            }
            None => {
                current.finished = true;
                let request = current.request.take()?;
                let interaction = CassetteInteraction {
                    request,
                    outcome: CassetteOutcome::Events {
                        events: std::mem::take(&mut current.events),
                    },
                };
                match persist_interaction(&current.state, interaction).await {
                    Ok(()) => None,
                    Err(cassette_error) => Some((
                        Err(ProviderError::Cassette(cassette_error.to_string())),
                        current,
                    )),
                }
            }
        }
    });
    Box::pin(stream)
}

async fn persist_interaction(
    state: &RecordState,
    interaction: CassetteInteraction,
) -> Result<(), CassetteError> {
    let mut guard = state.interactions.lock().await;
    guard.push(interaction);
    let cassette = Cassette {
        version: crate::harness::provider::cassette::CASSETTE_VERSION,
        id: state.id.as_str().to_owned(),
        interactions: guard.clone(),
    };
    state.store.save(&cassette).await?;
    Ok(())
}
