//! `/btw` 侧问浮层：问题、回答 Markdown、加载/错误与滚动。

use ratatui::Frame;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::app::side_question::SideQuestionView;
use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::{Palette, ThemeMode};
use crate::ui::markdown::markdown_lines;
use crate::ui::modal::popup::{popup, render_popup};
use crate::ui::text::{ELLIPSIS, truncate, wrap_text};

/// 侧问浮层期望宽度。
const SIDE_QUESTION_WIDTH: u16 = 92;
/// 侧问浮层期望高度。
const SIDE_QUESTION_HEIGHT: u16 = 22;
/// 边框占用列数。
const BORDER_COLUMNS: u16 = 2;
/// 题目最多展示行数。
const MAX_QUESTION_LINES: usize = 3;
/// 底部提示行数。
const HINT_ROWS: usize = 1;

/// 绘制侧问浮层。
pub(crate) fn draw_side_question(
    frame: &mut Frame,
    state: &AppState,
    view: &SideQuestionView,
    palette: Palette,
) {
    let area = popup(frame.area(), SIDE_QUESTION_WIDTH, SIDE_QUESTION_HEIGHT);
    let width = area.width.saturating_sub(BORDER_COLUMNS).max(1) as usize;
    let body_rows = area.height.saturating_sub(2).max(1) as usize;
    let mut header = wrap_text(&view.question, width)
        .into_iter()
        .take(MAX_QUESTION_LINES)
        .map(|line| {
            Line::from(Span::styled(
                truncate(&line, width, ELLIPSIS),
                Style::default().fg(palette.accent),
            ))
        })
        .collect::<Vec<_>>();
    header.push(Line::default());
    let header_rows = header.len();
    let visible_rows = body_rows
        .saturating_sub(header_rows.saturating_add(HINT_ROWS))
        .max(1);

    let mut body = if let Some(error) = &view.error {
        wrap_text(error, width)
            .into_iter()
            .map(|line| Line::from(Span::styled(line, Style::default().fg(palette.error))))
            .collect::<Vec<_>>()
    } else if let Some(answer) = &view.answer {
        let dark = !matches!(state.theme, ThemeMode::Light);
        markdown_lines(answer, width, palette, dark)
    } else {
        let loading = if state.settings.reduced_motion {
            text(state.locale, Text::SideQuestionLoading).to_owned()
        } else {
            let dots = ".".repeat((state.animation_frame % 3 + 1) as usize);
            format!("{} {dots}", text(state.locale, Text::SideQuestionLoading))
        };
        vec![Line::from(Span::styled(
            loading,
            Style::default().fg(palette.muted),
        ))]
    };
    let max_scroll = body.len().saturating_sub(visible_rows);
    let scroll = view.scroll.min(max_scroll);
    let mut lines = header;
    lines.extend(body.drain(..).skip(scroll).take(visible_rows));
    lines.push(Line::from(Span::styled(
        text(state.locale, Text::SideQuestionHint),
        Style::default().fg(palette.muted),
    )));
    render_popup(
        frame,
        area,
        text(state.locale, Text::SideQuestionTitle),
        lines,
        palette,
    );
}
