//! 事件溯源会话日志领域模型与纯函数投影 `derive_messages`。
//!
//! 日志是会话消息链的只追加事实源：`message_appended` 记录消息快照，
//! `head_changed` 记录活动时间线头移动（检查点恢复/回滚）；`derive_messages`
//! 按日志顺序重放并沿父链得到当前活动消息链。

use std::collections::{HashMap, HashSet};

use oc_protocol::MessageNode;
use serde_json::Value;

use crate::domain::error::StoreError;

/// 日志类型：消息追加。
pub const KIND_MESSAGE_APPENDED: &str = "message_appended";
/// 日志类型：活动时间线头变更。
pub const KIND_HEAD_CHANGED: &str = "head_changed";
/// `head_changed` 载荷中的头消息键。
pub const HEAD_MESSAGE_ID_KEY: &str = "head_message_id";

/// 会话日志条目类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionLogKind {
    /// 追加一条消息（载荷为序列化 `MessageNode`）。
    MessageAppended,
    /// 切换活动时间线头（载荷 `{head_message_id}`）。
    HeadChanged,
}

impl SessionLogKind {
    /// 稳定字符串（数据库存储与日志）。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MessageAppended => KIND_MESSAGE_APPENDED,
            Self::HeadChanged => KIND_HEAD_CHANGED,
        }
    }

    /// 解析稳定字符串；未知值返回 `None`。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            KIND_MESSAGE_APPENDED => Some(Self::MessageAppended),
            KIND_HEAD_CHANGED => Some(Self::HeadChanged),
            _ => None,
        }
    }
}

/// 会话日志条目（只追加，`seq` 在会话内从 1 严格递增）。
#[derive(Debug, Clone, PartialEq)]
pub struct SessionLogEntry {
    /// 会话内序号。
    pub seq: u64,
    /// 条目类型。
    pub kind: SessionLogKind,
    /// 类型化 JSON 载荷。
    pub payload: Value,
    /// 写入时间（UTC Unix 毫秒）。
    pub created_at_ms: u64,
}

/// 从会话日志重放得出当前活动消息链（root → head）。
///
/// 失败语义：载荷无法解析、消息会话不匹配、重复消息 ID、头引用缺失或父链成环
/// 均返回 [`StoreError::InvalidData`]。
pub fn derive_messages(
    session_id: &str,
    entries: &[SessionLogEntry],
) -> Result<Vec<MessageNode>, StoreError> {
    let mut by_id: HashMap<String, MessageNode> = HashMap::new();
    let mut head: Option<String> = None;
    for entry in entries {
        match entry.kind {
            SessionLogKind::MessageAppended => {
                let message: MessageNode =
                    serde_json::from_value(entry.payload.clone()).map_err(|error| {
                        StoreError::InvalidData(format!(
                            "会话日志消息载荷无效（seq={}）：{error}",
                            entry.seq
                        ))
                    })?;
                if message.session_id != session_id {
                    return Err(StoreError::InvalidData(format!(
                        "会话日志消息所属会话不匹配（seq={}）",
                        entry.seq
                    )));
                }
                head = Some(message.id.clone());
                by_id.insert(message.id.clone(), message);
            }
            SessionLogKind::HeadChanged => {
                head = entry
                    .payload
                    .get(HEAD_MESSAGE_ID_KEY)
                    .and_then(Value::as_str)
                    .map(str::to_owned);
            }
        }
    }
    let mut chain = Vec::new();
    let mut visited = HashSet::new();
    let mut cursor = head;
    while let Some(id) = cursor {
        if !visited.insert(id.clone()) {
            return Err(StoreError::InvalidData(format!(
                "会话 {session_id} 的日志消息链存在环"
            )));
        }
        let message = by_id.get(&id).ok_or_else(|| {
            StoreError::InvalidData(format!(
                "会话 {session_id} 的活动头或父消息不在日志中：{id}"
            ))
        })?;
        cursor = message.parent_id.clone();
        chain.push(message.clone());
    }
    chain.reverse();
    Ok(chain)
}
