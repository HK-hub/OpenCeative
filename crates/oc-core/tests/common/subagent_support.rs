//! 子代理集成测试夹具：按消息文本路由/可阻塞的脚本化 Provider 与条件等待辅助。

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use oc_core::Repositories;
use oc_core::harness::{
    AutoApprovalGateway, CancelToken, ChatMessage, ChatProvider, ChatRequest, ChatResponse,
    Harness, HarnessSettings, NativeExecutionEnvironment, ProviderError, ProviderEvent,
    ProviderFuture, ProviderStream, ToolContext,
};
use oc_protocol::ApprovalDecision;
use tokio::sync::Notify;
use tokio::sync::watch;

struct RouteEntry {
    key: String,
    response: ChatResponse,
}

struct BlockRule {
    key: String,
    release: std::sync::Arc<Notify>,
}

/// 按请求消息文本路由响应的脚本化 Provider；支持对匹配请求阻塞直到放行。
///
/// 与 `MockProvider` 的全局 FIFO 不同：后台子代理与父会话并发请求模型时，
/// 通过消息内容（父 prompt / 子 prompt / `<subagent-result>` 通知）路由响应，
/// 避免并发队列消费顺序竞争。
pub struct RoutingProvider {
    routes: Mutex<VecDeque<RouteEntry>>,
    requests: Mutex<Vec<ChatRequest>>,
    block: Mutex<Option<BlockRule>>,
}

impl RoutingProvider {
    /// 以 `(消息包含文本, 响应)` 路由表创建 Provider。
    pub fn new(routes: Vec<(&str, ChatResponse)>) -> Self {
        Self {
            routes: Mutex::new(
                routes
                    .into_iter()
                    .map(|(key, response)| RouteEntry {
                        key: key.to_owned(),
                        response,
                    })
                    .collect(),
            ),
            requests: Mutex::new(Vec::new()),
            block: Mutex::new(None),
        }
    }

    /// 当请求消息包含 `key` 时阻塞响应，直到 `release` 收到通知或请求被取消。
    pub fn block_on(&self, key: &str, release: std::sync::Arc<Notify>) {
        *self.block.lock().unwrap_or_else(PoisonError::into_inner) = Some(BlockRule {
            key: key.to_owned(),
            release,
        });
    }

    /// 追加一条按消息文本匹配的路由（用于运行时获取动态请求标识后注册响应）。
    pub fn add_route(&self, key: &str, response: ChatResponse) {
        self.routes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(RouteEntry {
                key: key.to_owned(),
                response,
            });
    }

    /// 返回已记录的全部请求快照。
    pub fn requests(&self) -> Vec<ChatRequest> {
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn pop_route(&self, text: &str) -> Option<ChatResponse> {
        let mut routes = self.routes.lock().unwrap_or_else(PoisonError::into_inner);
        let index = routes.iter().position(|route| text.contains(&route.key))?;
        routes.remove(index).map(|route| route.response)
    }

    fn take_block(&self, text: &str) -> Option<Arc<Notify>> {
        let mut block = self.block.lock().unwrap_or_else(PoisonError::into_inner);
        match block.as_ref() {
            Some(rule) if text.contains(&rule.key) => block.take().map(|rule| rule.release),
            _ => None,
        }
    }
}

impl ChatProvider for RoutingProvider {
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
            if *cancel.borrow() {
                return Err(ProviderError::Cancelled);
            }
            let text = request_text(&request);
            if let Some(release) = self.take_block(&text) {
                let mut cancel = cancel;
                if !*cancel.borrow() {
                    tokio::select! {
                        _ = release.notified() => {}
                        _ = wait_for_cancel(&mut cancel) => {
                            return Err(ProviderError::Cancelled);
                        }
                    }
                }
                if *cancel.borrow() {
                    return Err(ProviderError::Cancelled);
                }
            }
            let response = self.pop_route(&text).ok_or_else(|| {
                ProviderError::Protocol(format!("RoutingProvider 未匹配到路由：{text}"))
            })?;
            Ok(response_stream(request.model, response))
        })
    }
}

/// 拼接一组消息的文本内容，用于路由匹配与断言。
pub fn message_text(messages: &[ChatMessage]) -> String {
    messages
        .iter()
        .filter_map(|message| message.content.as_deref())
        .collect::<Vec<_>>()
        .join("\n")
}

/// 拼接一次模型请求的消息文本。
pub fn request_text(request: &ChatRequest) -> String {
    message_text(&request.messages)
}

fn response_stream(model: String, response: ChatResponse) -> ProviderStream {
    let mut events: Vec<Result<ProviderEvent, ProviderError>> =
        vec![Ok(ProviderEvent::ResponseStarted { model })];
    if let Some(content) = response.content {
        events.push(Ok(ProviderEvent::TextDelta { delta: content }));
    }
    for (index, call) in response.tool_calls.into_iter().enumerate() {
        events.push(Ok(ProviderEvent::ToolCallStarted {
            index,
            id: call.id.clone(),
            name: call.name.clone(),
        }));
        events.push(Ok(ProviderEvent::ToolCallDelta {
            index,
            arguments_delta: call.arguments.clone(),
        }));
        events.push(Ok(ProviderEvent::ToolCallCompleted { index, call }));
    }
    events.push(Ok(ProviderEvent::UsageReported {
        usage: response.usage,
    }));
    events.push(Ok(ProviderEvent::ResponseCompleted {
        finish_reason: None,
    }));
    Box::pin(futures_util::stream::iter(events))
}

async fn wait_for_cancel(cancel: &mut tokio::sync::watch::Receiver<bool>) {
    loop {
        if *cancel.borrow() {
            return;
        }
        match cancel.changed().await {
            Ok(()) => {}
            Err(_) => std::future::pending::<()>().await,
        }
    }
}

/// 等待异步条件成立；每个轮询检查条件，超时直接失败。
pub async fn wait_until<F, Fut>(timeout_ms: u64, mut condition: F)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        if condition().await {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "等待异步条件超时（{timeout_ms}ms）"
        );
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
}

/// 以指定 Provider、设置与仓储装配 Harness（审批默认放行，专注测试子代理逻辑）。
pub async fn harness_for(
    provider: Arc<dyn ChatProvider>,
    settings: HarnessSettings,
    repositories: &Repositories,
) -> Harness {
    Harness::new(
        repositories,
        provider,
        settings,
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness")
}

/// 构造工具上下文；返回的 `watch::Sender` 必须由调用方持有，避免取消通道被提前关闭。
pub fn tool_context(
    root: &Path,
    session_id: Option<&str>,
    settings: Arc<HarnessSettings>,
) -> (ToolContext, watch::Sender<bool>) {
    let (cancel_tx, cancel_rx) = watch::channel(false);
    let mut context = ToolContext::new(
        root.join("project"),
        settings,
        cancel_rx,
        Arc::new(NativeExecutionEnvironment),
    )
    .expect("构造工具上下文");
    if let Some(session_id) = session_id {
        context = context.with_session_id(session_id);
    }
    (context, cancel_tx)
}

/// 读取会话全部事件（测试上限 100）。
pub async fn events_of(repositories: &Repositories, session_id: &str) -> Vec<oc_protocol::Event> {
    repositories
        .events
        .list_events(session_id, 0, 100)
        .await
        .expect("读取事件")
        .events
}
