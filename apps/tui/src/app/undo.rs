//! 输入框撤销栈：clone-on-push 快照，pop 直接返回已分离快照。

/// 撤销栈容量。
pub const UNDO_STACK_CAPACITY: usize = 128;

/// 撤销栈。
#[derive(Debug, Clone, Default)]
pub struct UndoStack<S> {
    entries: Vec<S>,
}

impl<S: Clone> UndoStack<S> {
    /// 压入一个状态快照。
    pub fn push(&mut self, state: S) {
        self.entries.push(state);
        if self.entries.len() > UNDO_STACK_CAPACITY {
            let overflow = self.entries.len() - UNDO_STACK_CAPACITY;
            self.entries.drain(..overflow);
        }
    }

    /// 弹出最近快照。
    pub fn pop(&mut self) -> Option<S> {
        self.entries.pop()
    }

    /// 清空。
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// 快照数。
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 是否为空。
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}
