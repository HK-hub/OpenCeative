//! SSE 增量解码器与统一事件流桥接。
//!
//! 三个协议适配器共用字节流解码、取消传播与流结束语义，只在
//! [`SseParser`] 中处理各自的事件 JSON。

use std::collections::VecDeque;

use futures_util::StreamExt;

use crate::harness::execution::CancelToken;
use crate::harness::provider::transport::ByteStream;
use crate::harness::provider::{ProviderError, ProviderEvent, ProviderStream};

const MAX_SSE_LINE_BYTES: usize = 1_048_576;

/// 解码后的单个 SSE 事件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SseEvent {
    /// `event:` 字段（可选）。
    pub event: Option<String>,
    /// `data:` 字段拼接后的内容。
    pub data: String,
}

/// 按行累积并产出 SSE 事件的解码器。
#[derive(Debug, Default)]
pub(crate) struct SseDecoder {
    buffer: Vec<u8>,
    data_lines: Vec<String>,
    event_name: Option<String>,
}

impl SseDecoder {
    /// 喂入新字节并返回已完整解码的事件。
    pub fn feed(&mut self, bytes: &[u8]) -> Result<Vec<SseEvent>, ProviderError> {
        self.buffer.extend_from_slice(bytes);
        if self.buffer.len() > MAX_SSE_LINE_BYTES {
            return Err(ProviderError::Protocol("SSE 行超过最大缓冲上限".to_owned()));
        }
        let mut events = Vec::new();
        while let Some(position) = self.buffer.iter().position(|byte| *byte == b'\n') {
            let mut line: Vec<u8> = self.buffer.drain(..=position).collect();
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            let line = std::str::from_utf8(&line).map_err(|error| {
                ProviderError::Protocol(format!("SSE 行不是合法 UTF-8：{error}"))
            })?;
            if let Some(event) = self.process_line(line) {
                events.push(event);
            }
        }
        Ok(events)
    }

    /// 刷新缓冲区与最后一个未以空行结束的事件。
    pub fn finish(&mut self) -> Result<Vec<SseEvent>, ProviderError> {
        let mut events = Vec::new();
        if !self.buffer.is_empty() {
            let buffer = std::mem::take(&mut self.buffer);
            let line = String::from_utf8(buffer).map_err(|error| {
                ProviderError::Protocol(format!("SSE 行不是合法 UTF-8：{error}"))
            })?;
            if let Some(event) = self.process_line(line.trim_end_matches('\r')) {
                events.push(event);
            }
        }
        if let Some(event) = self.flush_event() {
            events.push(event);
        }
        Ok(events)
    }

    fn process_line(&mut self, line: &str) -> Option<SseEvent> {
        if line.is_empty() {
            return self.flush_event();
        }
        if line.starts_with(':') {
            return None;
        }
        let (field, value) = match line.split_once(':') {
            Some((field, value)) => (field, value.strip_prefix(' ').unwrap_or(value)),
            None => (line, ""),
        };
        match field {
            "event" => self.event_name = Some(value.to_owned()),
            "data" => self.data_lines.push(value.to_owned()),
            _ => {}
        }
        None
    }

    fn flush_event(&mut self) -> Option<SseEvent> {
        if self.data_lines.is_empty() {
            self.event_name = None;
            return None;
        }
        let data = self.data_lines.join("\n");
        self.data_lines.clear();
        Some(SseEvent {
            event: self.event_name.take(),
            data,
        })
    }
}

/// 各协议实现的事件解析器。
pub(crate) trait SseParser: Send {
    /// 处理单个 SSE 事件并产出零个或多个统一 Provider 事件。
    fn on_event(&mut self, event: SseEvent) -> Result<Vec<ProviderEvent>, ProviderError>;
    /// 流结束时刷新未完成的工具调用与终止事件。
    fn finish(&mut self) -> Result<Vec<ProviderEvent>, ProviderError>;
}

enum Step {
    Continue,
    Cancelled,
    Chunk(Option<Result<Vec<u8>, crate::harness::provider::TransportError>>),
}

/// 将字节流与协议解析器桥接为统一 [`ProviderStream`]。
pub(crate) fn sse_provider_stream<P: SseParser + 'static>(
    body: ByteStream,
    parser: P,
    cancel: CancelToken,
    initial_events: Vec<ProviderEvent>,
) -> ProviderStream {
    let pending: VecDeque<Result<ProviderEvent, ProviderError>> =
        initial_events.into_iter().map(Ok).collect();
    let initial_state = (body, SseDecoder::default(), parser, cancel, pending, false);
    let stream = futures_util::stream::unfold(
        initial_state,
        |(mut body, mut decoder, mut parser, mut cancel, mut pending, mut finished)| async move {
            let mut cancel_closed = false;
            loop {
                if let Some(item) = pending.pop_front() {
                    return Some((item, (body, decoder, parser, cancel, pending, finished)));
                }
                if finished {
                    return None;
                }
                if *cancel.borrow() {
                    finished = true;
                    pending.push_back(Err(ProviderError::Cancelled));
                    continue;
                }
                let step = tokio::select! {
                    result = cancel.changed(), if !cancel_closed => {
                        match result {
                            Ok(()) if *cancel.borrow() => Step::Cancelled,
                            Ok(()) => Step::Continue,
                            Err(_) => {
                                cancel_closed = true;
                                Step::Continue
                            }
                        }
                    }
                    chunk = body.next() => Step::Chunk(chunk),
                };
                match step {
                    Step::Continue => continue,
                    Step::Cancelled => {
                        finished = true;
                        pending.push_back(Err(ProviderError::Cancelled));
                    }
                    Step::Chunk(None) => {
                        finished = true;
                        let result = decoder
                            .finish()
                            .and_then(|events| process_events(&mut parser, events))
                            .and_then(|_| parser.finish());
                        match result {
                            Ok(events) => pending.extend(events.into_iter().map(Ok)),
                            Err(error) => pending.push_back(Err(error)),
                        }
                    }
                    Step::Chunk(Some(Ok(bytes))) => {
                        let result = decoder
                            .feed(&bytes)
                            .and_then(|events| process_events(&mut parser, events));
                        match result {
                            Ok(events) => pending.extend(events.into_iter().map(Ok)),
                            Err(error) => {
                                finished = true;
                                pending.push_back(Err(error));
                            }
                        }
                    }
                    Step::Chunk(Some(Err(error))) => {
                        finished = true;
                        pending.push_back(Err(ProviderError::Http(error.message().to_owned())));
                    }
                }
            }
        },
    );
    Box::pin(stream)
}

fn process_events<P: SseParser>(
    parser: &mut P,
    events: Vec<SseEvent>,
) -> Result<Vec<ProviderEvent>, ProviderError> {
    let mut output = Vec::new();
    for event in events {
        output.extend(parser.on_event(event)?);
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::{SseDecoder, SseEvent};

    #[test]
    fn decoder_handles_crlf_comments_multiline_and_split_chunks() {
        let mut decoder = SseDecoder::default();
        let first = decoder
            .feed(b": keep-alive\r\nevent: delta\r\ndata: {\"a\":\n")
            .expect("首块解码");
        assert!(first.is_empty());
        let second = decoder
            .feed(b"data: 1}\r\n\r\ndata: tail\n")
            .expect("次块解码");
        assert_eq!(second.len(), 1);
        assert_eq!(second[0].event.as_deref(), Some("delta"));
        assert_eq!(second[0].data, "{\"a\":\n1}");
        let tail = decoder.finish().expect("刷新尾块");
        assert_eq!(
            tail,
            vec![SseEvent {
                event: None,
                data: "tail".to_owned()
            }]
        );
    }
}
