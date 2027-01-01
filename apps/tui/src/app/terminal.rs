//! 终端面板状态：多终端 tab、增量读取游标与 vt100 屏幕解析。
//!
//! 终端会话由 Core 持有（`terminal.*` RPC），TUI 只保存本地视图状态；
//! 关闭面板不会终止终端，`x` 才调用 `terminal.kill`。

use oc_protocol::TerminalSessionDto;

use std::cell::Cell;
use std::num::NonZeroU16;

/// 单个终端 tab。
pub struct TerminalTab {
    /// Core 侧终端会话快照。
    pub session: TerminalSessionDto,
    /// vt100 屏幕解析器（消费增量输出）。
    pub parser: vt100::Parser,
    /// 下一次读取游标。
    pub cursor: u64,
    /// 是否已收到任何输出。
    pub received_output: bool,
}

impl TerminalTab {
    /// 由会话快照创建 tab。
    pub fn new(session: TerminalSessionDto) -> Self {
        let rows = NonZeroU16::new(session.rows).unwrap_or(NonZeroU16::MIN);
        let cols = NonZeroU16::new(session.cols).unwrap_or(NonZeroU16::MIN);
        Self {
            session,
            parser: vt100::Parser::new(rows, cols, 0),
            cursor: 0,
            received_output: false,
        }
    }

    /// 终端标识。
    pub fn id(&self) -> &str {
        &self.session.id
    }

    /// 是否仍在运行。
    pub fn is_running(&self) -> bool {
        self.session.status == TERMINAL_RUNNING
    }

    /// 同步尺寸（改变时重建解析器尺寸）。
    pub fn resize(&mut self, cols: u16, rows: u16) {
        if cols == 0 || rows == 0 {
            return;
        }
        self.session.cols = cols;
        self.session.rows = rows;
        let rows = NonZeroU16::new(rows).unwrap_or(NonZeroU16::MIN);
        let cols = NonZeroU16::new(cols).unwrap_or(NonZeroU16::MIN);
        self.parser.set_size(rows, cols);
    }
}

/// 终端运行中状态值。
pub const TERMINAL_RUNNING: &str = "running";

/// 终端面板状态。
#[derive(Default)]
pub struct TerminalState {
    /// 已加载的终端 tab。
    pub tabs: Vec<TerminalTab>,
    /// 当前选中的 tab 下标。
    pub active: usize,
    /// 是否处于输入转发模式（按键直接写入终端）。
    pub input_mode: bool,
    /// 面板最近一次渲染的内层尺寸（列、行），由绘制层写入（Cell 便于只读绘制更新）。
    pub view_size: Cell<Option<(u16, u16)>>,
}

impl TerminalState {
    /// 当前 tab。
    /// 当前 tab。
    pub fn current(&self) -> Option<&TerminalTab> {
        self.tabs.get(self.active)
    }

    /// 当前 tab 可变引用。
    pub fn current_mut(&mut self) -> Option<&mut TerminalTab> {
        let index = self.active;
        self.tabs.get_mut(index)
    }

    /// 按标识查找 tab 下标。
    pub fn index_of(&self, terminal_id: &str) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id() == terminal_id)
    }

    /// 选中指定终端。
    pub fn select(&mut self, terminal_id: &str) -> bool {
        if let Some(index) = self.index_of(terminal_id) {
            self.active = index;
            true
        } else {
            false
        }
    }

    /// 切换到下一 tab（循环）。
    pub fn next_tab(&mut self) {
        if !self.tabs.is_empty() {
            self.active = (self.active + 1) % self.tabs.len();
        }
    }

    /// 移除 tab 并修正选中下标。
    pub fn remove_tab(&mut self, terminal_id: &str) {
        if let Some(index) = self.index_of(terminal_id) {
            self.tabs.remove(index);
            if self.active >= self.tabs.len() {
                self.active = self.tabs.len().saturating_sub(1);
            }
        }
    }
}
