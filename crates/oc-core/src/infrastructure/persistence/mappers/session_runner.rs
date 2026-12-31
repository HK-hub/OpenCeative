//! 会话唤醒 doorbell 实体到领域来源枚举的映射。

use crate::domain::error::StoreError;
use crate::domain::repositories::WakeSource;
use crate::infrastructure::persistence::entities;

/// 把领域来源转换为稳定数据库字符串。
pub(crate) fn wake_source_to_str(source: WakeSource) -> &'static str {
    source.as_str()
}

/// 把数据库字符串解析为领域来源；未知值视为存储数据损坏。
pub(crate) fn wake_source_from_str(value: &str) -> Result<WakeSource, StoreError> {
    WakeSource::parse(value)
        .ok_or_else(|| StoreError::InvalidData(format!("未知的会话唤醒来源：{value}")))
}

/// 把 doorbell 实体映射为领域来源。
pub(crate) fn wakeup_to_source(
    model: entities::session_wakeup::Model,
) -> Result<WakeSource, StoreError> {
    wake_source_from_str(&model.source)
}
