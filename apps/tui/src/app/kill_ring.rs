//! Emacs 风格 kill-ring：连续删除累积为一条，支持 yank 与 yank-pop。

/// kill-ring 容量。
pub const KILL_RING_CAPACITY: usize = 32;

/// kill-ring。
#[derive(Debug, Clone, Default)]
pub struct KillRing {
    entries: Vec<String>,
    /// yank-pop 轮转游标（相对最新一条的偏移）。
    rotation: usize,
}

impl KillRing {
    /// 记录一段被删除的文本。
    ///
    /// `accumulate` 为真时与最近一条合并（`prepend` 决定合并方向）。
    pub fn push(&mut self, text: &str, prepend: bool, accumulate: bool) {
        if text.is_empty() {
            return;
        }
        self.rotation = 0;
        if accumulate && let Some(last) = self.entries.pop() {
            let merged = if prepend {
                format!("{text}{last}")
            } else {
                format!("{last}{text}")
            };
            self.entries.push(merged);
            return;
        }
        self.entries.push(text.to_owned());
        if self.entries.len() > KILL_RING_CAPACITY {
            let overflow = self.entries.len() - KILL_RING_CAPACITY;
            self.entries.drain(..overflow);
        }
    }

    /// 最近一条（不修改环）。
    pub fn peek(&self) -> Option<&str> {
        self.entries
            .len()
            .checked_sub(1 + self.rotation)
            .and_then(|index| self.entries.get(index))
            .map(String::as_str)
    }

    /// 轮转到更旧的一条并返回。
    pub fn rotate(&mut self) -> Option<&str> {
        if self.entries.is_empty() {
            return None;
        }
        self.rotation = (self.rotation + 1) % self.entries.len();
        self.peek()
    }

    /// 重置轮转游标（插入新内容后调用）。
    pub fn reset_rotation(&mut self) {
        self.rotation = 0;
    }

    /// 条目数。
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 是否为空。
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}
