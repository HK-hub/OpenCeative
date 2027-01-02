//! 多仓库工作区差异查看器：仓库 tabs、分面切换、统一 diff 着色与未跟踪文件列表。

use std::path::Path;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::app::modal::{DiffTab, DiffView};
use crate::app::state::AppState;
use crate::i18n::{Arg, Text, text, text_with};
use crate::theme::Palette;
use crate::ui::diff::line_style;
use crate::ui::modal::popup::render_popup;
use crate::ui::text::{ELLIPSIS, truncate};

/// 查看器相对终端边缘的内缩量。
const DIFF_INSET: u16 = 1;
/// 边框占用的列数。
const BORDER_COLUMNS: u16 = 2;
/// 边框占用的行数。
const BORDER_ROWS: u16 = 2;
/// 底部操作提示占用的行数。
const HINT_ROWS: u16 = 1;
/// 分面标签之间分隔符。
const TAB_SEPARATOR: &str = "  ";

/// 绘制差异查看器。
pub(crate) fn draw_diff(frame: &mut Frame, state: &AppState, view: &DiffView, palette: Palette) {
    let outer = frame.area();
    let area = Rect::new(
        outer.x.saturating_add(DIFF_INSET),
        outer.y.saturating_add(DIFF_INSET),
        outer.width.saturating_sub(DIFF_INSET * 2),
        outer.height.saturating_sub(DIFF_INSET * 2),
    );
    let width = area.width.saturating_sub(BORDER_COLUMNS) as usize;
    let body_rows = area
        .height
        .saturating_sub(BORDER_ROWS)
        .saturating_sub(HINT_ROWS) as usize;
    let lines = build_lines(state, view, width, palette);
    let max_scroll = lines.len().saturating_sub(body_rows.max(1));
    let offset = view.scroll.min(max_scroll);
    let mut visible: Vec<Line> = lines.into_iter().skip(offset).take(body_rows).collect();
    visible.push(Line::from(Span::styled(
        text(state.locale, Text::TextOutputHint),
        Style::default().fg(palette.muted),
    )));
    render_popup(
        frame,
        area,
        text(state.locale, Text::DiffTitle),
        visible,
        palette,
    );
}

/// 组装查看器全部行（未截断滚动窗口）；前四行固定对应 `CONTENT_START_LINE`。
fn build_lines(
    state: &AppState,
    view: &DiffView,
    width: usize,
    palette: Palette,
) -> Vec<Line<'static>> {
    let mut lines = vec![
        Line::from(Span::styled(
            format!(
                "{}: {}",
                text(state.locale, Text::StatusItemCwd),
                view.root()
            ),
            Style::default().fg(palette.muted),
        )),
        repo_tabs_line(state, view, palette),
        tabs_line(state, view, palette),
        warning_line(state, view, palette),
    ];
    match view.tab {
        DiffTab::Staged | DiffTab::Unstaged => {
            let diff = view.active_diff();
            if diff.is_empty() {
                lines.push(Line::from(Span::styled(
                    text(state.locale, Text::DiffEmpty),
                    Style::default().fg(palette.muted),
                )));
            }
            for raw in diff.lines() {
                lines.push(Line::from(Span::styled(
                    truncate(raw, width, ELLIPSIS),
                    line_style(raw, palette),
                )));
            }
        }
        DiffTab::Untracked => {
            if view.untracked().is_empty() {
                lines.push(Line::from(Span::styled(
                    text(state.locale, Text::DiffEmpty),
                    Style::default().fg(palette.muted),
                )));
            }
            for path in view.untracked() {
                lines.push(Line::from(Span::styled(
                    format!("+ {path}"),
                    Style::default().fg(palette.success),
                )));
            }
        }
    }
    lines
}

fn repo_tabs_line(state: &AppState, view: &DiffView, palette: Palette) -> Line<'static> {
    let mut spans = Vec::new();
    for (index, repository) in view.repositories.iter().enumerate() {
        if index > 0 {
            spans.push(Span::raw(TAB_SEPARATOR));
        }
        let label = repo_label(&repository.root);
        let active = index == view.repo_index;
        let body = if active {
            format!("[{label}]")
        } else {
            format!(" {label} ")
        };
        let mut style = Style::default().fg(if active {
            palette.accent
        } else {
            palette.muted
        });
        if active {
            style = style.add_modifier(Modifier::BOLD);
        }
        spans.push(Span::styled(body, style));
    }
    if spans.is_empty() {
        return Line::from(Span::styled(
            text(state.locale, Text::DiffEmpty),
            Style::default().fg(palette.muted),
        ));
    }
    Line::from(spans)
}

fn tabs_line(state: &AppState, view: &DiffView, palette: Palette) -> Line<'static> {
    let mut spans = Vec::new();
    for (index, tab) in DiffTab::ALL.into_iter().enumerate() {
        if index > 0 {
            spans.push(Span::raw(TAB_SEPARATOR));
        }
        let label = match tab {
            DiffTab::Staged => text(state.locale, Text::DiffTabStaged),
            DiffTab::Unstaged => text(state.locale, Text::DiffTabUnstaged),
            DiffTab::Untracked => text(state.locale, Text::DiffTabUntracked),
        };
        let active = tab == view.tab;
        let body = if active {
            format!("[{label}]")
        } else {
            format!(" {label} ")
        };
        let mut style = Style::default().fg(if active {
            palette.accent
        } else {
            palette.muted
        });
        if active {
            style = style.add_modifier(Modifier::BOLD);
        }
        spans.push(Span::styled(body, style));
    }
    Line::from(spans)
}

fn warning_line(state: &AppState, view: &DiffView, palette: Palette) -> Line<'static> {
    if view.truncated() {
        return Line::from(Span::styled(
            text(state.locale, Text::DiffTruncated),
            Style::default().fg(palette.warning),
        ));
    }
    if view.skipped.is_empty() {
        return Line::default();
    }
    let message = text_with(
        state.locale,
        Text::DiffSkipped,
        &[Arg::literal(view.skipped.len().to_string())],
    );
    Line::from(Span::styled(message, Style::default().fg(palette.warning)))
}

fn repo_label(root: &str) -> String {
    Path::new(root)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .map_or_else(|| root.to_owned(), str::to_owned)
}
