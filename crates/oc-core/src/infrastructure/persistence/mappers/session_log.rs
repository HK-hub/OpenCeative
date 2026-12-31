//! 会话日志实体与领域值对象映射。

use crate::domain::error::StoreError;
use crate::domain::session_log::{SessionLogEntry, SessionLogKind};
use crate::infrastructure::persistence::entities;

use super::common::to_u64;

pub(crate) fn session_log_to_domain(
    model: entities::session_log::Model,
) -> Result<SessionLogEntry, StoreError> {
    let kind = SessionLogKind::parse(&model.kind)
        .ok_or_else(|| StoreError::InvalidData(format!("未知会话日志类型：{}", model.kind)))?;
    let payload = serde_json::from_str(&model.payload_json)?;
    Ok(SessionLogEntry {
        seq: to_u64(model.seq),
        kind,
        payload,
        created_at_ms: to_u64(model.created_at_ms),
    })
}
