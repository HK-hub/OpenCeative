//! 持久终端会话（列出、启动、写入、增量读取、调整尺寸、终止与移除）的类型化方法。

use oc_protocol::{
    TerminalIdParams, TerminalKillResult, TerminalListParams, TerminalListResult,
    TerminalReadParams, TerminalReadResult, TerminalRemoveResult, TerminalResizeParams,
    TerminalResizeResult, TerminalSessionDto, TerminalSpawnParams, TerminalSpawnResult,
    TerminalWriteParams, TerminalWriteResult, methods,
};

use crate::client::CoreClient;
use crate::error::ClientError;

impl CoreClient {
    /// 列出终端会话（可按会话过滤）。
    pub async fn list_terminals(
        &self,
        session_id: Option<&str>,
    ) -> Result<Vec<TerminalSessionDto>, ClientError> {
        let result: TerminalListResult = self
            .call(
                methods::TERMINAL_LIST,
                &TerminalListParams {
                    session_id: session_id.map(str::to_owned),
                },
            )
            .await?;
        Ok(result.sessions)
    }

    /// 启动持久终端会话。
    pub async fn spawn_terminal(
        &self,
        params: TerminalSpawnParams,
    ) -> Result<TerminalSessionDto, ClientError> {
        let result: TerminalSpawnResult = self.call(methods::TERMINAL_SPAWN, &params).await?;
        Ok(result.session)
    }

    /// 向终端写入输入（内容需由调用方 base64 编码）。
    pub async fn write_terminal(
        &self,
        terminal_id: &str,
        data_base64: &str,
    ) -> Result<TerminalWriteResult, ClientError> {
        self.call(
            methods::TERMINAL_WRITE,
            &TerminalWriteParams {
                terminal_id: terminal_id.to_owned(),
                data_base64: data_base64.to_owned(),
            },
        )
        .await
    }

    /// 从游标增量读取终端输出。
    pub async fn read_terminal(
        &self,
        terminal_id: &str,
        after_cursor: Option<u64>,
        max_bytes: Option<usize>,
    ) -> Result<TerminalReadResult, ClientError> {
        self.call(
            methods::TERMINAL_READ,
            &TerminalReadParams {
                terminal_id: terminal_id.to_owned(),
                after_cursor,
                max_bytes,
            },
        )
        .await
    }

    /// 调整终端会话尺寸。
    pub async fn resize_terminal(
        &self,
        terminal_id: &str,
        cols: u16,
        rows: u16,
    ) -> Result<TerminalSessionDto, ClientError> {
        let result: TerminalResizeResult = self
            .call(
                methods::TERMINAL_RESIZE,
                &TerminalResizeParams {
                    terminal_id: terminal_id.to_owned(),
                    cols,
                    rows,
                },
            )
            .await?;
        Ok(result.session)
    }

    /// 终止终端会话进程。
    pub async fn kill_terminal(
        &self,
        terminal_id: &str,
    ) -> Result<TerminalKillResult, ClientError> {
        self.call(
            methods::TERMINAL_KILL,
            &TerminalIdParams {
                terminal_id: terminal_id.to_owned(),
            },
        )
        .await
    }

    /// 移除终端会话记录。
    pub async fn remove_terminal(
        &self,
        terminal_id: &str,
    ) -> Result<TerminalRemoveResult, ClientError> {
        self.call(
            methods::TERMINAL_REMOVE,
            &TerminalIdParams {
                terminal_id: terminal_id.to_owned(),
            },
        )
        .await
    }
}
