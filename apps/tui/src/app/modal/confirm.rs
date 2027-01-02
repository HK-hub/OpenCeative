//! 删除会话确认浮层状态（`/delete`）。

/// 删除确认：仅 `y`/`Y` 确认，其余键取消。
#[derive(Debug, Clone)]
pub struct DeleteConfirm {
    /// 待删除会话标识。
    pub session_id: String,
    /// 待删除会话标题。
    pub title: String,
}

/// 终止任务确认：确认后仅终止本会话列举出的后台任务与终端。
#[derive(Debug, Clone)]
pub struct StopConfirm {
    /// 所属会话标识。
    pub session_id: String,
    /// 待终止的后台任务标识。
    pub background_ids: Vec<String>,
    /// 待终止的终端标识。
    pub terminal_ids: Vec<String>,
}
