//! SSE 增量解码器与统一事件流桥接。
//!
//! SSE 帧解析复用 `sse-stream`（与官方 `rmcp` 同款实现），本项目只保留
//! 事件大小上限保护、取消传播、协议事件适配与流结束语义；三个协议适配器
//! 共用该桥接，只在 [`SseParser`] 中处理各自的事件 JSON。

use std::collections::VecDeque;

use bytes::Bytes;
use futures_util::stream::BoxStream;
use futures_util::{StreamExt, stream};
use sse_stream::{Error as SseStreamError, Sse, SseStream};

use crate::harness::execution::CancelToken;
use crate::harness::provider::transport::ByteStream;
use crate::harness::provider::{ProviderError, ProviderEvent, ProviderStream};

/// 单个 SSE 事件允许保留的最大字节数（数据行拼接与换行合计）。
const MAX_SSE_EVENT_BYTES: usize = 1_048_576;

/// 解码后的单个 SSE 事件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SseEvent {
    /// `event:` 字段（可选）。
    pub event: Option<String>,
    /// `data:` 字段拼接后的内容。
    pub data: String,
}

/// 各协议实现的事件解析器。
pub(crate) trait SseParser: Send {
    /// 处理单个 SSE 事件并产出零个或多个统一 Provider 事件。
    fn on_event(&mut self, event: SseEvent) -> Result<Vec<ProviderEvent>, ProviderError>;
    /// 流结束时刷新未完成的工具调用与终止事件。
    fn finish(&mut self) -> Result<Vec<ProviderEvent>, ProviderError>;
}

/// SSE 字节流包装层错误：底层传输失败或单事件超过上限。
#[derive(Debug, thiserror::Error)]
enum BoundedSseError {
    /// 底层字节流错误。
    #[error("SSE 传输错误：{0}")]
    Transport(String),
    /// 单个事件超过最大字节数。
    #[error("SSE 事件超过最大字节上限 {0} 字节")]
    EventTooLarge(usize),
}

/// 跟踪单个 SSE 事件保留字节数，防止对端用超长事件耗尽内存。
///
/// 空行结束当前事件并清零计数；注释行不计入保留字节；多行 `data` 之间的
/// 换行按 1 字节计入，与 `sse-stream` 的拼接结果一致。
struct SseEventSizeLimiter {
    max_size: usize,
    retained_size: usize,
    line_size: usize,
    line_is_comment: bool,
    previous_was_cr: bool,
}

impl SseEventSizeLimiter {
    fn new(max_size: usize) -> Self {
        Self {
            max_size,
            retained_size: 0,
            line_size: 0,
            line_is_comment: false,
            previous_was_cr: false,
        }
    }

    fn observe(&mut self, chunk: &[u8]) -> Result<(), ()> {
        for &byte in chunk {
            if self.previous_was_cr {
                self.previous_was_cr = false;
                if byte == b'\n' {
                    continue;
                }
            }
            match byte {
                b'\r' => {
                    self.finish_line()?;
                    self.previous_was_cr = true;
                }
                b'\n' => self.finish_line()?,
                _ => {
                    if self.line_size == 0 {
                        self.line_is_comment = byte == b':';
                    }
                    self.line_size = self.line_size.saturating_add(1);
                    self.check_limit()?;
                }
            }
        }
        Ok(())
    }

    fn finish_line(&mut self) -> Result<(), ()> {
        if self.line_size == 0 {
            self.retained_size = 0;
        } else if !self.line_is_comment {
            self.retained_size = self
                .retained_size
                .saturating_add(self.line_size)
                .saturating_add(1);
        }
        self.line_size = 0;
        self.line_is_comment = false;
        self.check_limit()
    }

    fn check_limit(&self) -> Result<(), ()> {
        if self.retained_size.saturating_add(self.line_size) > self.max_size {
            Err(())
        } else {
            Ok(())
        }
    }
}

/// 将原始字节流包装为带上限校验的字节流。
fn bounded_sse_bytes(
    body: ByteStream,
    max_event_bytes: usize,
) -> impl stream::Stream<Item = Result<Bytes, BoundedSseError>> + Send {
    let state = (body, SseEventSizeLimiter::new(max_event_bytes), false);
    stream::unfold(state, |(mut body, mut limiter, failed)| async move {
        if failed {
            return None;
        }
        match body.next().await {
            None => None,
            Some(Ok(chunk)) => {
                if limiter.observe(&chunk).is_err() {
                    let error = BoundedSseError::EventTooLarge(limiter.max_size);
                    Some((Err(error), (body, limiter, true)))
                } else {
                    Some((Ok(chunk), (body, limiter, false)))
                }
            }
            Some(Err(error)) => Some((
                Err(BoundedSseError::Transport(error.message().to_owned())),
                (body, limiter, true),
            )),
        }
    })
}

enum Step {
    Continue,
    ChannelClosed,
    Event(Option<Result<Sse, SseStreamError>>),
}

struct SseBridge<P> {
    events: BoxStream<'static, Result<Sse, SseStreamError>>,
    parser: P,
    cancel: CancelToken,
    pending: VecDeque<Result<ProviderEvent, ProviderError>>,
    finished: bool,
    cancel_closed: bool,
}

impl<P: SseParser> SseBridge<P> {
    fn new(
        body: ByteStream,
        parser: P,
        cancel: CancelToken,
        initial_events: Vec<ProviderEvent>,
    ) -> Self {
        let events: BoxStream<'static, Result<Sse, SseStreamError>> =
            SseStream::from_bytes_stream(bounded_sse_bytes(body, MAX_SSE_EVENT_BYTES)).boxed();
        Self {
            events,
            parser,
            cancel,
            pending: initial_events.into_iter().map(Ok).collect(),
            finished: false,
            cancel_closed: false,
        }
    }

    async fn next_item(&mut self) -> Option<Result<ProviderEvent, ProviderError>> {
        loop {
            if let Some(item) = self.pending.pop_front() {
                return Some(item);
            }
            if self.finished {
                return None;
            }
            if *self.cancel.borrow() {
                self.finish_cancelled();
                continue;
            }
            match self.next_step().await {
                Step::Continue => {}
                Step::ChannelClosed => self.cancel_closed = true,
                Step::Event(None) => self.finish_parser(),
                Step::Event(Some(Err(error))) => {
                    self.finished = true;
                    self.pending.push_back(Err(map_sse_error(error)));
                }
                Step::Event(Some(Ok(event))) => self.handle_event(event),
            }
        }
    }

    async fn next_step(&mut self) -> Step {
        let cancel_closed = self.cancel_closed;
        let cancel = &mut self.cancel;
        let events = &mut self.events;
        tokio::select! {
            result = cancel.changed(), if !cancel_closed => match result {
                Ok(()) => Step::Continue,
                Err(_) => Step::ChannelClosed,
            },
            event = events.next() => Step::Event(event),
        }
    }

    fn finish_cancelled(&mut self) {
        self.finished = true;
        self.pending.push_back(Err(ProviderError::Cancelled));
    }

    fn finish_parser(&mut self) {
        self.finished = true;
        match self.parser.finish() {
            Ok(output) => self.pending.extend(output.into_iter().map(Ok)),
            Err(error) => self.pending.push_back(Err(error)),
        }
    }

    fn handle_event(&mut self, sse: Sse) {
        let Some(data) = sse.data else {
            return;
        };
        let event = SseEvent {
            event: sse.event,
            data,
        };
        match self.parser.on_event(event) {
            Ok(output) => self.pending.extend(output.into_iter().map(Ok)),
            Err(error) => {
                self.finished = true;
                self.pending.push_back(Err(error));
            }
        }
    }
}

/// 将字节流与协议解析器桥接为统一 [`ProviderStream`]。
pub(crate) fn sse_provider_stream<P: SseParser + 'static>(
    body: ByteStream,
    parser: P,
    cancel: CancelToken,
    initial_events: Vec<ProviderEvent>,
) -> ProviderStream {
    let state = SseBridge::new(body, parser, cancel, initial_events);
    let stream = stream::unfold(state, |mut state| async move {
        let item = state.next_item().await?;
        Some((item, state))
    });
    Box::pin(stream)
}

fn map_sse_error(error: SseStreamError) -> ProviderError {
    match error {
        SseStreamError::Body(error) => match error.downcast_ref::<BoundedSseError>() {
            Some(BoundedSseError::EventTooLarge(max_size)) => {
                ProviderError::Protocol(format!("SSE 事件超过最大字节上限 {max_size} 字节"))
            }
            Some(BoundedSseError::Transport(message)) => {
                ProviderError::StreamAborted(message.clone())
            }
            None => ProviderError::Protocol(format!("SSE 解析失败：{error}")),
        },
        other => ProviderError::Protocol(format!("SSE 解析失败：{other}")),
    }
}
