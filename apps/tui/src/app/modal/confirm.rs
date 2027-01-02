//! 删除会话确认浮层状态（`/delete`）。

/// 删除确认：仅 `y`/`Y` 确认，其余键取消。
#[derive(Debug, Clone)]
pub struct DeleteConfirm {
    /// 待删除会话标识。
    pub session_id: String,
    /// 待删除会话标题。
    pub title: String,
}
