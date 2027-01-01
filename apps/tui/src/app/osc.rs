//! 终端 OSC 控制序列（剪贴板、标题、桌面通知）与能力探测。
//!
//! 仅生成转义序列字符串，写入由主循环执行；测试可直接断言生成结果。
//! 能力不足时降级：通知退化为 BEL（`\x07`），标题与 OSC 52 为通用序列。

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

/// 通知能力分级。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifySupport {
    /// 支持 OSC 777（rxvt-unicode / wezterm / foot 等）。
    Osc777,
    /// 支持 OSC 9（Windows Terminal / ConEmu / iTerm2）。
    Osc9,
    /// 仅支持 BEL。
    Bell,
}

/// 终端能力探测结果（由环境变量推断，无法探测时取最保守降级）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalCaps {
    /// 通知支持级别。
    pub notify: NotifySupport,
    /// 是否支持内联图片（kitty graphics / iTerm2 inline images）。
    pub inline_images: bool,
}

/// 依据环境变量探测终端能力。
pub fn detect_caps() -> TerminalCaps {
    let wt = std::env::var_os("WT_SESSION").is_some();
    let term_program = std::env::var("TERM_PROGRAM").unwrap_or_default();
    let term = std::env::var("TERM").unwrap_or_default();
    let notify = if wt || term_program.eq_ignore_ascii_case("iTerm.app") {
        NotifySupport::Osc9
    } else if term_program.eq_ignore_ascii_case("WezTerm")
        || term_program.eq_ignore_ascii_case("ghostty")
        || term.contains("foot")
    {
        NotifySupport::Osc777
    } else {
        NotifySupport::Bell
    };
    let inline_images = std::env::var_os("KITTY_WINDOW_ID").is_some()
        || term_program.eq_ignore_ascii_case("WezTerm")
        || term_program.eq_ignore_ascii_case("iTerm.app");
    TerminalCaps {
        notify,
        inline_images,
    }
}

/// 生成 OSC 52 剪贴板复制序列（选择剪贴板 `c`）。
pub fn osc52_copy(text: &str) -> String {
    let encoded = STANDARD.encode(text.as_bytes());
    format!("\x1b]52;c;{encoded}\x07")
}

/// 生成设置终端标题序列（OSC 0）。
pub fn set_title(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .filter(|character| !character.is_control())
        .collect();
    format!("\x1b]0;{cleaned}\x07")
}

/// 生成桌面通知序列（按能力降级）。
pub fn notify(title: &str, body: &str, support: NotifySupport) -> String {
    let clean_title = sanitize(title);
    let clean_body = sanitize(body);
    match support {
        NotifySupport::Osc777 => format!("\x1b]777;notify;{clean_title};{clean_body}\x07"),
        NotifySupport::Osc9 => format!("\x1b]9;{clean_title}: {clean_body}\x07"),
        NotifySupport::Bell => "\x07".to_owned(),
    }
}

fn sanitize(value: &str) -> String {
    value
        .chars()
        .filter(|character| !character.is_control() && *character != ';')
        .collect()
}
