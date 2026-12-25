//! 无头 PTY 终端查询应答模型：复用 `vt100` 解析器与回调，不自行实现终端协议栈。
//!
//! Windows ConPTY 与 TUI 应用会发送 DA1、DSR、CPR、DECRQM、Kitty 键盘能力与 OSC 颜色
//! 查询，等待真实终端应答。本模块在 reader 线程内维护一个最小屏幕状态，通过回调生成
//! 应答并用非阻塞队列写回；队列满或会话终止时丢弃应答，绝不阻塞输出排空。

use std::num::NonZeroU16;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tokio::sync::mpsc;
use vt100::{Callbacks, Parser, Screen};

use crate::harness::execution::types::TerminalSize;

const MIN_VT_COLS: u16 = 2;
const SYNC_OUTPUT_MODE: u16 = 2026;
const DA1_REPLY: &[u8] = b"\x1b[?1;2c";
const DSR_OK_REPLY: &[u8] = b"\x1b[0n";
const KITTY_FLAGS_DISABLED_REPLY: &[u8] = b"\x1b[?0u";
const BEL: u8 = 0x07;
const OSC_FOREGROUND: u8 = 10;
const OSC_BACKGROUND: u8 = 11;
const OSC_CURSOR: u8 = 12;

/// 无头终端的查询应答模型（reader 线程独占解析，句柄通过互斥锁调整尺寸）。
pub(crate) struct TerminalQueryModel {
    parser: Parser<QueryTap>,
}

impl TerminalQueryModel {
    /// 创建指定尺寸的查询应答模型。
    pub(crate) fn new(
        size: TerminalSize,
        replies: mpsc::Sender<Vec<u8>>,
        stopped: Arc<AtomicBool>,
    ) -> Self {
        let (rows, cols) = vt_dimensions(size);
        let tap = QueryTap {
            replies,
            stopped,
            sync_output: false,
            colors: ColorState::default(),
        };
        Self {
            parser: Parser::new_with_callbacks(rows, cols, 0, tap),
        }
    }

    /// 喂入一段 PTY 输出；跨块的控制序列由 `vt100` 保持状态。
    pub(crate) fn process(&mut self, bytes: &[u8]) {
        self.parser.process(bytes);
    }

    /// 同步终端尺寸，保证 CPR/窗口尺寸应答与真实窗口一致。
    pub(crate) fn resize(&mut self, size: TerminalSize) {
        let (rows, cols) = vt_dimensions(size);
        self.parser.set_size(rows, cols);
    }
}

fn vt_dimensions(size: TerminalSize) -> (NonZeroU16, NonZeroU16) {
    let rows = NonZeroU16::new(size.rows.max(1)).unwrap_or(NonZeroU16::MIN);
    let cols = NonZeroU16::new(size.cols.max(MIN_VT_COLS)).unwrap_or(NonZeroU16::MIN);
    (rows, cols)
}

struct QueryTap {
    replies: mpsc::Sender<Vec<u8>>,
    stopped: Arc<AtomicBool>,
    sync_output: bool,
    colors: ColorState,
}

impl QueryTap {
    fn reply(&self, bytes: impl Into<Vec<u8>>) {
        if self.stopped.load(Ordering::Acquire) {
            return;
        }
        let _ = self.replies.try_send(bytes.into());
    }

    fn handle_osc(&mut self, params: &[&[u8]]) {
        let [code_raw, payload] = params else {
            return;
        };
        let Some(code) = parse_osc_code(code_raw) else {
            return;
        };
        if *payload == b"?" {
            if let Some(color) = self.colors.get(code) {
                self.reply(encode_osc_color(code, color));
            }
            return;
        }
        if let Some(color) = parse_color(payload) {
            self.colors.set(code, color);
        }
    }
}

impl Callbacks for QueryTap {
    fn unhandled_csi(
        &mut self,
        screen: &mut Screen,
        i1: Option<u8>,
        i2: Option<u8>,
        params: &[&[u16]],
        c: char,
    ) {
        match (i1, i2, c) {
            (Some(b'?'), None, 'h' | 'l')
                if params
                    .iter()
                    .any(|values| values.len() == 1 && values[0] == SYNC_OUTPUT_MODE) =>
            {
                self.sync_output = c == 'h';
            }
            (Some(b'?'), Some(b'$'), 'p') if only_param(params, SYNC_OUTPUT_MODE) => {
                let state = if self.sync_output { 1 } else { 2 };
                self.reply(format!("\x1b[?{SYNC_OUTPUT_MODE};{state}$y"));
            }
            (Some(b'?'), None, 'u') if only_param(params, 0) => {
                self.reply(KITTY_FLAGS_DISABLED_REPLY);
            }
            (None, None, 'c') if only_param(params, 0) => self.reply(DA1_REPLY),
            (None, None, 'n') if only_param(params, 5) => self.reply(DSR_OK_REPLY),
            (None, None, 'n') if only_param(params, 6) => {
                self.reply(cursor_position_reply(screen, false));
            }
            (Some(b'?'), None, 'n') if only_param(params, 6) => {
                self.reply(cursor_position_reply(screen, true));
            }
            (None, None, 't') if only_param(params, 18) => {
                let (rows, cols) = screen.size();
                self.reply(format!("\x1b[8;{};{}t", rows.get(), cols.get()));
            }
            _ => {}
        }
    }

    fn unhandled_osc(&mut self, _: &mut Screen, params: &[&[u8]]) {
        self.handle_osc(params);
    }
}

fn cursor_position_reply(screen: &Screen, private: bool) -> Vec<u8> {
    let (row, col) = screen.cursor_position();
    let (_, cols) = screen.size();
    let col = col.min(cols.get().saturating_sub(1));
    let prefix = if private { "?" } else { "" };
    format!(
        "\x1b[{prefix}{};{}R",
        row.saturating_add(1),
        col.saturating_add(1)
    )
    .into_bytes()
}

fn only_param(params: &[&[u16]], expected: u16) -> bool {
    match params {
        [] => expected == 0,
        [values] => values.len() == 1 && values[0] == expected,
        _ => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rgb8 {
    red: u8,
    green: u8,
    blue: u8,
}

impl Rgb8 {
    const fn new(red: u8, green: u8, blue: u8) -> Self {
        Self { red, green, blue }
    }
}

struct ColorState {
    foreground: Rgb8,
    background: Rgb8,
    cursor: Rgb8,
}

impl Default for ColorState {
    fn default() -> Self {
        Self {
            foreground: Rgb8::new(0xf0, 0xf0, 0xf0),
            background: Rgb8::new(0x00, 0x00, 0x00),
            cursor: Rgb8::new(0xf0, 0xf0, 0xf0),
        }
    }
}

impl ColorState {
    fn get(&self, code: u8) -> Option<Rgb8> {
        match code {
            OSC_FOREGROUND => Some(self.foreground),
            OSC_BACKGROUND => Some(self.background),
            OSC_CURSOR => Some(self.cursor),
            _ => None,
        }
    }

    fn set(&mut self, code: u8, color: Rgb8) {
        match code {
            OSC_FOREGROUND => self.foreground = color,
            OSC_BACKGROUND => self.background = color,
            OSC_CURSOR => self.cursor = color,
            _ => {}
        }
    }
}

fn parse_osc_code(raw: &[u8]) -> Option<u8> {
    let code = std::str::from_utf8(raw).ok()?.parse::<u8>().ok()?;
    matches!(code, OSC_FOREGROUND | OSC_BACKGROUND | OSC_CURSOR).then_some(code)
}

fn encode_osc_color(code: u8, color: Rgb8) -> Vec<u8> {
    let red = u16::from(color.red) * 257;
    let green = u16::from(color.green) * 257;
    let blue = u16::from(color.blue) * 257;
    let mut reply = format!("\x1b]{code};rgb:{red:04x}/{green:04x}/{blue:04x}").into_bytes();
    reply.push(BEL);
    reply
}

fn parse_color(payload: &[u8]) -> Option<Rgb8> {
    let text = std::str::from_utf8(payload).ok()?.trim();
    if let Some(hex) = text.strip_prefix('#') {
        return parse_hex_color(hex);
    }
    let rest = text.strip_prefix("rgb:")?;
    let mut parts = rest.split('/');
    let red = parse_rgb_component(parts.next()?)?;
    let green = parse_rgb_component(parts.next()?)?;
    let blue = parse_rgb_component(parts.next()?)?;
    parts
        .next()
        .is_none()
        .then_some(Rgb8::new(red, green, blue))
}

fn parse_hex_color(value: &str) -> Option<Rgb8> {
    if value.len() != 6 {
        return None;
    }
    Some(Rgb8::new(
        u8::from_str_radix(&value[0..2], 16).ok()?,
        u8::from_str_radix(&value[2..4], 16).ok()?,
        u8::from_str_radix(&value[4..6], 16).ok()?,
    ))
}

fn parse_rgb_component(value: &str) -> Option<u8> {
    if value.is_empty() || value.len() > 4 {
        return None;
    }
    let parsed = u16::from_str_radix(value, 16).ok()?;
    let max = (1_u32 << (4 * value.len())) - 1;
    let scaled = (u32::from(parsed) * 255 + max / 2) / max;
    u8::try_from(scaled).ok()
}
