//! 后台任务输出环形缓冲：按字节有界，支持按绝对偏移增量读取。

use std::collections::VecDeque;

/// 有界输出缓冲。
#[derive(Debug)]
pub(crate) struct OutputBuffer {
    data: VecDeque<u8>,
    capacity: usize,
    total: u64,
}

impl OutputBuffer {
    /// 以字节上限创建缓冲（至少 1 字节）。
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            data: VecDeque::new(),
            capacity: capacity.max(1),
            total: 0,
        }
    }

    /// 追加输出；超出上限时丢弃最旧字节。
    pub(crate) fn push(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.data.push_back(*byte);
            self.total = self.total.saturating_add(1);
        }
        while self.data.len() > self.capacity {
            self.data.pop_front();
        }
    }

    /// 从绝对偏移读取增量内容，返回 `(文本, 下次偏移, 是否丢失前缀)`。
    pub(crate) fn read_from(&self, offset: u64) -> (String, u64, bool) {
        let buffered = self.data.len() as u64;
        let floor = self.total.saturating_sub(buffered);
        let lost_prefix = offset < floor;
        let start = offset.max(floor).min(self.total);
        let skip = (start - floor) as usize;
        let bytes: Vec<u8> = self.data.iter().skip(skip).copied().collect();
        // 只在完整 UTF-8 字符边界推进读取偏移：跨块被截断的多字节序列留到下次读取，
        // 避免把同一个字符解码成乱码后再次重复。
        let (content, consumed) = decode_utf8_prefix(&bytes);
        (content, start + consumed as u64, lost_prefix)
    }

    /// 已写入总字节数。
    pub(crate) fn total(&self) -> u64 {
        self.total
    }

    /// 是否发生过输出丢弃（总量超过当前缓冲）。
    pub(crate) fn truncated(&self) -> bool {
        self.total > self.data.len() as u64
    }
}

fn decode_utf8_prefix(bytes: &[u8]) -> (String, usize) {
    match std::str::from_utf8(bytes) {
        Ok(text) => (text.to_owned(), bytes.len()),
        Err(error) if error.error_len().is_none() => {
            let valid = error.valid_up_to();
            let text = std::str::from_utf8(&bytes[..valid])
                .map(str::to_owned)
                .unwrap_or_default();
            (text, valid)
        }
        Err(_) => (String::from_utf8_lossy(bytes).into_owned(), bytes.len()),
    }
}
