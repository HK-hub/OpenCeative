//! 目录浏览浮层：提示词模板、技能、记忆、事件触发、MCP elicitation 与工具。

use ratatui::Frame;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::app::keys_catalog::catalog_entries;
use crate::app::overlay_state::CatalogKind;
use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::Palette;
use crate::ui::overlay::{popup, render_popup, selected_style};
use crate::ui::text::{ELLIPSIS, POINTER_ACTIVE, POINTER_NONE, truncate};

/// 面板标题文案键。
const fn title_key(kind: CatalogKind) -> Text {
    match kind {
        CatalogKind::Prompts => Text::CatalogTitlePrompts,
        CatalogKind::Skills => Text::CatalogTitleSkills,
        CatalogKind::Memory => Text::CatalogTitleMemory,
        CatalogKind::Triggers => Text::CatalogTitleTriggers,
        CatalogKind::Mcp => Text::CatalogTitleMcp,
        CatalogKind::Tools => Text::CatalogTitleTools,
    }
}

/// 面板操作提示文案键。
const fn hint_key(kind: CatalogKind) -> Text {
    match kind {
        CatalogKind::Prompts => Text::CatalogHintPrompts,
        CatalogKind::Skills => Text::CatalogHintSkills,
        CatalogKind::Memory => Text::CatalogHintMemory,
        CatalogKind::Triggers => Text::CatalogHintTriggers,
        CatalogKind::Mcp => Text::CatalogHintMcp,
        CatalogKind::Tools => Text::CatalogHintTools,
    }
}

/// 绘制目录浏览浮层。
pub(super) fn draw_catalog(
    frame: &mut Frame,
    state: &AppState,
    kind: CatalogKind,
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), 80, 22);
    let max_width = area.width.saturating_sub(4) as usize;
    let entries = catalog_entries(state, kind);
    let mut lines = Vec::new();
    if entries.is_empty() {
        lines.push(Line::from(Span::styled(
            text(state.locale, Text::EmptyList),
            Style::default().fg(palette.muted),
        )));
    }
    for (index, (label, detail)) in entries.iter().enumerate() {
        let marker = if index == selected {
            POINTER_ACTIVE
        } else {
            POINTER_NONE
        };
        let line = if detail.is_empty() {
            format!("{marker}{label}")
        } else {
            format!("{marker}{label}  {detail}")
        };
        lines.push(Line::from(Span::styled(
            truncate(&line, max_width, ELLIPSIS),
            selected_style(palette, index == selected),
        )));
    }
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        text(state.locale, hint_key(kind)),
        Style::default().fg(palette.muted),
    )));
    render_popup(
        frame,
        area,
        text(state.locale, title_key(kind)),
        lines,
        palette,
    );
}
