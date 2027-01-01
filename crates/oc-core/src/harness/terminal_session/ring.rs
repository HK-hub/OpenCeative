//! 有界滚动输出缓冲：以绝对字节游标支持增量读取与溢出截断。

/// 有界滚动缓冲；`total_written` 单调递增，游标永不复用。
#[derive(Debug)]
pub struct OutputRing {
    capacity: usize,
    bytes: Vec<u8>,
    total_written: u64,
    truncated: bool,
}

impl OutputRing {
    /// 创建指定容量的滚动缓冲；容量低于下限时钳制到下限。
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(super::types::MIN_TERMINAL_SESSION_SCROLLBACK_BYTES);
        Self {
            capacity,
            bytes: Vec::new(),
            total_written: 0,
            truncated: false,
        }
    }

    /// 追加输出；超过容量时丢弃最早字节并标记截断。
    pub fn push(&mut self, chunk: &[u8]) {
        if chunk.is_empty() {
            return;
        }
        self.total_written = self.total_written.saturating_add(chunk.len() as u64);
        if chunk.len() >= self.capacity {
            self.bytes.clear();
            self.bytes
                .extend_from_slice(&chunk[chunk.len() - self.capacity..]);
            self.truncated = true;
            return;
        }
        let overflow = self.bytes.len().saturating_add(chunk.len());
        if overflow > self.capacity {
            let discard = overflow - self.capacity;
            self.bytes.drain(..discard);
            self.truncated = true;
        }
        self.bytes.extend_from_slice(chunk);
    }

    /// 读取 `after_cursor` 之后最多 `max_bytes` 字节。
    ///
    /// 游标早于缓冲起点时返回最早可用数据并标记截断；游标超前于当前总量时
    /// 视为已追平（返回空数据）。返回 `(data, next_cursor, total_written, truncated)`。
    pub fn read_after(&self, after_cursor: u64, max_bytes: usize) -> (Vec<u8>, u64, u64, bool) {
        let base = self.total_written - self.bytes.len() as u64;
        let (start, truncated) = if after_cursor < base {
            (0_usize, true)
        } else {
            let offset = (after_cursor - base) as usize;
            if offset >= self.bytes.len() {
                return (Vec::new(), self.total_written, self.total_written, false);
            }
            (offset, false)
        };
        let end = start.saturating_add(max_bytes.max(1)).min(self.bytes.len());
        let data = self.bytes[start..end].to_vec();
        let next_cursor = base + end as u64;
        (data, next_cursor, self.total_written, truncated)
    }

    /// 累计写入总字节数。
    pub fn total_written(&self) -> u64 {
        self.total_written
    }

    /// 是否发生过滚动丢弃。
    pub fn truncated(&self) -> bool {
        self.truncated
    }
}
