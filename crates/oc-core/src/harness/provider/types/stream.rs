//! Provider 异步调用与事件流的 boxed 类型别名。

use std::future::Future;
use std::pin::Pin;

use futures_util::Stream;

use super::super::error::ProviderError;
use super::request::ProviderEvent;

/// Provider 异步调用返回的 boxed future。
pub type ProviderFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 统一 Provider 事件流；流内错误与事件共用同一通道，避免伪造完成。
pub type ProviderStream = Pin<Box<dyn Stream<Item = Result<ProviderEvent, ProviderError>> + Send>>;
