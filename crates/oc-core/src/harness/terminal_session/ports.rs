//! 持久终端会话监督端口。

use super::types::{
    TerminalFuture, TerminalOutputChunk, TerminalSessionError, TerminalSessionInfo,
    TerminalSpawnRequest,
};

/// 终端会话监督器端口：进程内实现与守护进程客户端实现共享同一契约。
pub trait TerminalSessionSupervisor: Send + Sync {
    /// 启动一个后台 PTY 会话；超过会话上限或参数非法时失败。
    fn spawn(
        &self,
        request: TerminalSpawnRequest,
    ) -> TerminalFuture<'_, Result<TerminalSessionInfo, TerminalSessionError>>;

    /// 向会话标准输入写入原始字节。
    fn write(
        &self,
        terminal_id: &str,
        data: Vec<u8>,
    ) -> TerminalFuture<'_, Result<(), TerminalSessionError>>;

    /// 读取游标之后的输出；`after_cursor=None` 表示读取当前缓冲中最早可用数据。
    fn read(
        &self,
        terminal_id: &str,
        after_cursor: Option<u64>,
        max_bytes: usize,
    ) -> TerminalFuture<'_, Result<TerminalOutputChunk, TerminalSessionError>>;

    /// 调整终端尺寸。
    fn resize(
        &self,
        terminal_id: &str,
        cols: u16,
        rows: u16,
    ) -> TerminalFuture<'_, Result<TerminalSessionInfo, TerminalSessionError>>;

    /// 列出会话；可按关联会话过滤。
    fn list(
        &self,
        session_id: Option<&str>,
    ) -> TerminalFuture<'_, Result<Vec<TerminalSessionInfo>, TerminalSessionError>>;

    /// 终止会话进程但保留记录与已捕获输出。
    fn terminate(
        &self,
        terminal_id: &str,
    ) -> TerminalFuture<'_, Result<bool, TerminalSessionError>>;

    /// 终止并移除会话记录。
    fn remove(&self, terminal_id: &str) -> TerminalFuture<'_, Result<bool, TerminalSessionError>>;
}
