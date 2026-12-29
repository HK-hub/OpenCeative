//! 瞬时事件总线：模型/工具增量只实时广播，不写入 SQLite。

use std::sync::Arc;

use oc_protocol::{TransientEvent, TransientEventNotification};
use tokio::sync::broadcast;

/// 订阅者队列容量；慢消费者必须收到失步信号并重同步，不阻塞 turn。
pub const TRANSIENT_CHANNEL_CAPACITY: usize = 256;

/// 瞬时事件发布端口。
pub trait TransientEventSink: Send + Sync {
    /// 发布一条瞬时事件；无订阅者时静默丢弃。
    fn publish(&self, notification: TransientEventNotification);
}

/// 进程内有界广播总线；IPC 连接通过 [`Self::subscribe`] 消费增量。
#[derive(Clone)]
pub struct TransientEventBus {
    sender: broadcast::Sender<TransientEventNotification>,
}

impl Default for TransientEventBus {
    fn default() -> Self {
        let (sender, _) = broadcast::channel(TRANSIENT_CHANNEL_CAPACITY);
        Self { sender }
    }
}

impl TransientEventBus {
    /// 创建空总线。
    pub fn new() -> Self {
        Self::default()
    }

    /// 订阅后续瞬时事件。
    pub fn subscribe(&self) -> broadcast::Receiver<TransientEventNotification> {
        self.sender.subscribe()
    }
}

impl TransientEventSink for TransientEventBus {
    fn publish(&self, notification: TransientEventNotification) {
        let _ = self.sender.send(notification);
    }
}

/// 可注入的共享总线句柄。
pub type SharedTransientEventBus = Arc<TransientEventBus>;

/// 构建 turn 内瞬时事件载荷。
pub fn transient_notification(
    session_id: &str,
    run_id: &str,
    turn_id: &str,
    seq: u64,
    event: TransientEvent,
) -> TransientEventNotification {
    TransientEventNotification {
        session_id: session_id.to_owned(),
        run_id: run_id.to_owned(),
        turn_id: turn_id.to_owned(),
        seq,
        event,
    }
}
