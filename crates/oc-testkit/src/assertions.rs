//! 事件流断言辅助：序号连续、按类型计数与读取最后一条事件。

use oc_protocol::{Event, EventKind};

/// 断言会话事件序号从 1 开始严格连续递增（无丢失、无重复）。
pub fn assert_contiguous_event_seq(events: &[Event]) {
    for (index, event) in events.iter().enumerate() {
        let expected = u64::try_from(index).unwrap_or(u64::MAX).saturating_add(1);
        assert_eq!(
            event.seq, expected,
            "事件序号不连续：期望 {expected}，实际 {}（{:?}）",
            event.seq, event.kind
        );
    }
}

/// 统计指定类型事件数量。
#[must_use]
pub fn count_events(events: &[Event], kind: EventKind) -> usize {
    events.iter().filter(|event| event.kind == kind).count()
}

/// 返回最后一条指定类型事件。
#[must_use]
pub fn last_event(events: &[Event], kind: EventKind) -> Option<&Event> {
    events.iter().rev().find(|event| event.kind == kind)
}
