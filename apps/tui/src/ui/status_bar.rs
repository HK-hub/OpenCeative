//! 状态栏渲染：按用户配置的条目顺序把状态投影为徽标行。

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::app::state::AppState;
use crate::app::status_line::{StatusItem, resolve_items};
use crate::theme::Palette;

use super::status_items::render_item;

/// 条目分隔符。
const SEPARATOR: &str = " │ ";

/// 生效条目顺序（设置为空或全部非法时回落默认顺序）。
pub(super) fn effective_items(state: &AppState) -> Vec<StatusItem> {
    resolve_items(&state.settings.status_line)
}

/// 按条目顺序生成徽标 spans（条件条目无数据时静默）。
pub(super) fn status_spans(
    state: &AppState,
    items: &[StatusItem],
    palette: Palette,
) -> Vec<Span<'static>> {
    let mut spans: Vec<Span<'static>> = Vec::new();
    for item in items {
        let Some((text, color)) = render_item(state, *item, palette) else {
            continue;
        };
        if !spans.is_empty() {
            spans.push(Span::styled(SEPARATOR, Style::default().fg(palette.muted)));
        }
        spans.push(Span::styled(
            format!(" {text} "),
            Style::default().fg(color),
        ));
    }
    spans
}

/// 绘制底部状态栏（超宽时按显示宽度裁剪，避免溢出到其他区域）。
pub fn draw_status(frame: &mut Frame, state: &AppState, area: Rect, palette: Palette) {
    let spans = status_spans(state, &effective_items(state), palette);
    let clipped = clip_spans(spans, area.width as usize, palette);
    frame.render_widget(Paragraph::new(Line::from(clipped)), area);
}

/// 按可用宽度裁剪 spans（保留样式，超出部分截断并追加省略号）。
fn clip_spans(spans: Vec<Span<'static>>, max_width: usize, palette: Palette) -> Vec<Span<'static>> {
    let mut result: Vec<Span<'static>> = Vec::new();
    let mut used = 0_usize;
    for span in spans {
        let width = super::text::display_width(&span.content);
        if used + width <= max_width {
            used += width;
            result.push(span);
            continue;
        }
        let remaining = max_width.saturating_sub(used);
        if remaining > 0 {
            result.push(Span::styled(
                super::text::truncate(&span.content, remaining, super::text::ELLIPSIS),
                span.style,
            ));
        }
        result.push(Span::styled(
            super::text::ELLIPSIS,
            Style::default().fg(palette.muted),
        ));
        return result;
    }
    result
}
