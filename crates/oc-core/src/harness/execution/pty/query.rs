//! 无头 PTY 的终端查询应答器。
//!
//! Windows ConPTY 启动时会发送 `CSI 6n`（查询光标位置）等控制序列并等待终端回复；
//! 无真实终端模拟器时若不回复，子进程会停在启动阶段。本模块按字节流解析查询并
//! 生成最小应答，兼容查询跨多次读取被拆分的情况。

const MAX_QUERY_LEN: usize = 4;
const CURSOR_POSITION_QUERY: &[u8] = b"\x1b[6n";
const CURSOR_POSITION_REPLY: &[u8] = b"\x1b[1;1R";
const DEVICE_ATTRIBUTES_QUERY: &[u8] = b"\x1b[c";
const DEVICE_ATTRIBUTES_REPLY: &[u8] = b"\x1b[?1;2c";

/// 维护跨块边界的查询前缀，输出需要写回终端输入的应答字节。
#[derive(Debug, Default)]
pub(super) struct TerminalQueryResponder {
    pending: Vec<u8>,
}

impl TerminalQueryResponder {
    /// 输入一段 PTY 输出，返回需要写回输入队列的应答（无查询时为空）。
    pub(super) fn feed(&mut self, chunk: &[u8]) -> Vec<u8> {
        self.pending.extend_from_slice(chunk);
        let mut replies = Vec::new();
        loop {
            if let Some(index) = find_query(&self.pending) {
                let query_len = if self.pending[index..].starts_with(CURSOR_POSITION_QUERY) {
                    CURSOR_POSITION_QUERY.len()
                } else {
                    DEVICE_ATTRIBUTES_QUERY.len()
                };
                replies.extend_from_slice(if query_len == CURSOR_POSITION_QUERY.len() {
                    CURSOR_POSITION_REPLY
                } else {
                    DEVICE_ATTRIBUTES_REPLY
                });
                self.pending.drain(..index + query_len);
                continue;
            }
            self.retain_partial_prefix();
            break;
        }
        replies
    }

    fn retain_partial_prefix(&mut self) {
        let keep = (0..=self.pending.len().min(MAX_QUERY_LEN))
            .rev()
            .find(|&len| {
                let suffix = &self.pending[self.pending.len() - len..];
                CURSOR_POSITION_QUERY.starts_with(suffix)
                    || DEVICE_ATTRIBUTES_QUERY.starts_with(suffix)
            })
            .unwrap_or(0);
        let start = self.pending.len() - keep;
        self.pending.drain(..start);
    }
}

fn find_query(bytes: &[u8]) -> Option<usize> {
    let cursor = find_subslice(bytes, CURSOR_POSITION_QUERY);
    let attributes = find_subslice(bytes, DEVICE_ATTRIBUTES_QUERY);
    match (cursor, attributes) {
        (Some(left), Some(right)) => Some(left.min(right)),
        (Some(index), None) | (None, Some(index)) => Some(index),
        (None, None) => None,
    }
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}
