//! 会话事件流：把持久事件、瞬时增量与 desync 通知归一为 `ClientEvent`。
//!
//! `EventStream` 维护持久事件游标 `cursor`；连接关闭或广播滞后时丢弃旧订阅，
//! 下一次 `next()` 会以 `after_seq=cursor` 重新 `event.subscribe` 由服务端补发缺口。

use oc_protocol::{
    Event, EventDesyncNotice, EventNotification, RpcNotification, TransientEventNotification,
    methods,
};
use tokio::sync::broadcast;

use crate::client::CoreClient;
use crate::error::ClientError;

/// 客户端统一事件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientEvent {
    /// 持久事件（按 `seq` 递增；投影按序号去重）。
    Persistent(Event),
    /// 瞬时流式增量（仅当前尝试，不落库）。
    Delta(TransientEventNotification),
    /// 事件流失步：需要重新拉取会话快照/历史后继续。
    Desync {
        /// 发生失步的会话。
        session_id: String,
        /// 当前已知游标。
        after_seq: u64,
    },
}

enum ParsedNotification {
    Event(Event),
    Delta(TransientEventNotification),
    Desync(u64),
}

/// 单个会话的事件流；调用方循环 `next().await` 消费。
pub struct EventStream {
    client: CoreClient,
    session_id: String,
    cursor: u64,
    subscription: Option<broadcast::Receiver<RpcNotification>>,
}

impl EventStream {
    /// 以指定游标创建事件流（首次 `next()` 时才建立订阅）。
    pub fn new(client: CoreClient, session_id: impl Into<String>, after_seq: u64) -> Self {
        Self {
            client,
            session_id: session_id.into(),
            cursor: after_seq,
            subscription: None,
        }
    }

    /// 当前已交付的最后持久事件序号。
    pub fn cursor(&self) -> u64 {
        self.cursor
    }

    /// 会话标识。
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// 获取下一条客户端事件；连接关闭时返回 [`ClientError::ConnectionClosed`]，
    /// 调用方可退避后再次调用以触发自动重连与续订。
    pub async fn next(&mut self) -> Result<ClientEvent, ClientError> {
        loop {
            if self.subscription.is_none() {
                let receiver = self
                    .client
                    .subscribe_with_receiver(&self.session_id, self.cursor)
                    .await?;
                self.subscription = Some(receiver);
            }
            let Some(receiver) = self.subscription.as_mut() else {
                return Err(ClientError::ConnectionClosed);
            };
            match receiver.recv().await {
                Ok(notification) => match parse_notification(&self.session_id, &notification)? {
                    Some(ParsedNotification::Event(event)) => {
                        if event.seq <= self.cursor {
                            continue;
                        }
                        if event.seq > self.cursor.saturating_add(1) {
                            self.subscription = None;
                            return Ok(ClientEvent::Desync {
                                session_id: self.session_id.clone(),
                                after_seq: self.cursor,
                            });
                        }
                        self.cursor = event.seq;
                        return Ok(ClientEvent::Persistent(event));
                    }
                    Some(ParsedNotification::Delta(delta)) => {
                        return Ok(ClientEvent::Delta(delta));
                    }
                    Some(ParsedNotification::Desync(after_seq)) => {
                        self.subscription = None;
                        return Ok(ClientEvent::Desync {
                            session_id: self.session_id.clone(),
                            after_seq: after_seq.min(self.cursor),
                        });
                    }
                    None => continue,
                },
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    self.subscription = None;
                    return Ok(ClientEvent::Desync {
                        session_id: self.session_id.clone(),
                        after_seq: self.cursor,
                    });
                }
                Err(broadcast::error::RecvError::Closed) => {
                    self.subscription = None;
                    return Err(ClientError::ConnectionClosed);
                }
            }
        }
    }
}

fn parse_notification(
    session_id: &str,
    notification: &RpcNotification,
) -> Result<Option<ParsedNotification>, ClientError> {
    let Some(params) = notification.params.as_ref() else {
        return Ok(None);
    };
    match notification.method.as_str() {
        methods::EVENT_NOTIFICATION => {
            let payload: EventNotification =
                serde_json::from_value(params.clone()).map_err(protocol_error)?;
            if payload.event.session_id != session_id {
                return Ok(None);
            }
            Ok(Some(ParsedNotification::Event(payload.event)))
        }
        methods::EVENT_DELTA_NOTIFICATION => {
            let payload: TransientEventNotification =
                serde_json::from_value(params.clone()).map_err(protocol_error)?;
            if payload.session_id != session_id {
                return Ok(None);
            }
            Ok(Some(ParsedNotification::Delta(payload)))
        }
        methods::EVENT_DESYNC_NOTIFICATION => {
            let payload: EventDesyncNotice =
                serde_json::from_value(params.clone()).map_err(protocol_error)?;
            if payload.session_id != session_id {
                return Ok(None);
            }
            Ok(Some(ParsedNotification::Desync(payload.after_seq)))
        }
        _ => Ok(None),
    }
}

fn protocol_error(error: serde_json::Error) -> ClientError {
    ClientError::Protocol(error.to_string())
}
