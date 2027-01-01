//! 浮层共用绘制原语：居中几何、带边框容器与选中行样式。
//!
//! 所有浮层共用同一套几何与视觉规则，避免各渲染器各自计算留白、
//! 边框与高亮，导致同一终端尺寸下浮层位置或样式漂移。

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::theme::Palette;

/// 浮层与终端边缘保留的空白列数/行数。
const POPUP_MARGIN: u16 = 2;
/// 浮层最小可用宽度，避免极窄终端下出现零宽渲染。
const MIN_POPUP_WIDTH: u16 = 10;
/// 浮层最小可用高度。
const MIN_POPUP_HEIGHT: u16 = 3;

/// 计算居中浮层几何。
///
/// 期望尺寸会先被裁剪到终端可用区域（扣除 [`POPUP_MARGIN`]）之内，
/// 再提升到最小尺寸，保证小终端下仍可渲染。
pub(crate) fn popup(area: Rect, desired_width: u16, desired_height: u16) -> Rect {
    let width = desired_width
        .min(area.width.saturating_sub(POPUP_MARGIN))
        .max(MIN_POPUP_WIDTH);
    let height = desired_height
        .min(area.height.saturating_sub(POPUP_MARGIN))
        .max(MIN_POPUP_HEIGHT);
    let x = area.x + (area.width.saturating_sub(width)) / 2;
    let y = area.y + (area.height.saturating_sub(height)) / 2;
    Rect::new(x, y, width, height)
}

/// 渲染带边框的浮层容器。
pub(crate) fn render_popup(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    lines: Vec<Line>,
    palette: Palette,
) {
    frame.render_widget(Clear, area);
    let block = Block::bordered()
        .border_style(Style::default().fg(palette.accent))
        .title(format!(" {title} "));
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

/// 选中行样式：强调色前景 + 选中背景 + 加粗。
pub(crate) fn selected_style(palette: Palette, selected: bool) -> Style {
    if selected {
        Style::default()
            .fg(palette.accent)
            .bg(palette.selection_bg)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(palette.fg)
    }
}
