//! 工具参数/结果的 unified diff 卡片渲染。

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

use crate::theme::Palette;
use crate::ui::text::wrap_text;

/// 最大渲染行数（避免超长输出刷屏）。
const MAX_DIFF_LINES: usize = 240;

/// 判断文本是否看起来像 unified diff。
pub fn looks_like_diff(text: &str) -> bool {
    if text.lines().any(|line| {
        line.starts_with("@@")
            || line.starts_with("+++ ")
            || line.starts_with("--- ")
            || line.starts_with("diff --git")
    }) {
        return true;
    }
    let changed = text
        .lines()
        .filter(|line| line.starts_with('+') || line.starts_with('-'))
        .count();
    text.contains('\n') && changed >= 2
}

/// 按 diff 语义着色追加行。
pub fn push_diff_lines(
    lines: &mut Vec<Line<'static>>,
    text: &str,
    width: usize,
    palette: Palette,
    indent: usize,
) {
    let prefix = " ".repeat(indent);
    let content_width = width.saturating_sub(indent).max(8);
    for (index, raw) in text.lines().enumerate() {
        if index >= MAX_DIFF_LINES {
            lines.push(Line::from(Span::styled(
                format!("{prefix}… diff truncated"),
                Style::default().fg(palette.muted),
            )));
            break;
        }
        let style = line_style(raw, palette);
        for part in wrap_text(raw, content_width).into_iter().take(2) {
            lines.push(Line::from(Span::styled(format!("{prefix}{part}"), style)));
        }
    }
}

pub(crate) fn line_style(line: &str, palette: Palette) -> Style {
    if line.starts_with("+++") || line.starts_with("---") || line.starts_with("diff --git") {
        return Style::default()
            .fg(palette.muted)
            .add_modifier(Modifier::BOLD);
    }
    if line.starts_with("@@") {
        return Style::default().fg(palette.accent);
    }
    if line.starts_with('+') {
        return Style::default().fg(Color::Green);
    }
    if line.starts_with('-') {
        return Style::default().fg(Color::Red);
    }
    Style::default().fg(palette.muted)
}
