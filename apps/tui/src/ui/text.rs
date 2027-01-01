//! 终端文本宽度、截断与换行工具（CJK/Emoji 安全）。

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// 显示宽度（CJK 全角按 2 列）。
pub fn display_width(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

/// 截断省略号（全部截断处统一使用）。
pub const ELLIPSIS: &str = "…";

/// 列表选中指针。
pub const POINTER_ACTIVE: &str = "▸ ";

/// 列表未选中占位。
pub const POINTER_NONE: &str = "  ";

/// 按显示宽度截断并追加省略号。
pub fn truncate(text: &str, max_width: usize, ellipsis: &str) -> String {
    if max_width == 0 {
        return String::new();
    }
    if display_width(text) <= max_width {
        return text.to_owned();
    }
    let ellipsis_width = display_width(ellipsis);
    if ellipsis_width >= max_width {
        return take_width(text, max_width);
    }
    let mut result = take_width(text, max_width - ellipsis_width);
    result.push_str(ellipsis);
    result
}

fn take_width(text: &str, max_width: usize) -> String {
    let mut width = 0_usize;
    let mut out = String::new();
    for grapheme in text.graphemes(true) {
        let grapheme_width = UnicodeWidthStr::width(grapheme);
        if width + grapheme_width > max_width {
            break;
        }
        width += grapheme_width;
        out.push_str(grapheme);
    }
    out
}

/// 按显示宽度换行；保留显式换行符，长英文词按宽度硬切。
pub fn wrap_text(text: &str, max_width: usize) -> Vec<String> {
    let max_width = max_width.max(1);
    let mut lines = Vec::new();
    for raw_line in text.split('\n') {
        if raw_line.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut current = String::new();
        let mut current_width = 0_usize;
        for grapheme in raw_line.graphemes(true) {
            let grapheme_width = UnicodeWidthStr::width(grapheme).max(
                grapheme
                    .chars()
                    .next()
                    .and_then(UnicodeWidthChar::width)
                    .unwrap_or(1),
            );
            if current_width + grapheme_width > max_width && !current.is_empty() {
                lines.push(std::mem::take(&mut current));
                current_width = 0;
            }
            current.push_str(grapheme);
            current_width += grapheme_width;
        }
        if !current.is_empty() {
            lines.push(current);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}
