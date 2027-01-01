//! 权限规则页：当前权限模式与规则条目（id / effect / subject）。

use ratatui::Frame;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::app::state::AppState;
use crate::i18n::{Arg, Text, text, text_with};
use crate::theme::Palette;
use crate::ui::modal::popup::{popup, render_popup, selected_style};
use crate::ui::text::{ELLIPSIS, POINTER_ACTIVE, POINTER_NONE, truncate};

/// 规则页期望宽度。
const RULES_WIDTH: u16 = 80;
/// 规则页期望高度。
const RULES_HEIGHT: u16 = 22;
/// 边框占用的列数。
const BORDER_COLUMNS: u16 = 4;
/// 未知字段占位。
const UNKNOWN_FIELD: &str = "?";
/// 无活动会话时的占位。
const NO_ACTIVE_MODE: &str = "-";

/// 绘制权限规则页。
pub(crate) fn draw_rules(frame: &mut Frame, state: &AppState, selected: usize, palette: Palette) {
    let area = popup(frame.area(), RULES_WIDTH, RULES_HEIGHT);
    let max_width = area.width.saturating_sub(BORDER_COLUMNS) as usize;
    let mode = state
        .active
        .as_ref()
        .map(|active| active.permission_mode.as_str())
        .unwrap_or(NO_ACTIVE_MODE);
    let mut lines = vec![Line::from(Span::styled(
        text_with(
            state.locale,
            Text::RulesModeLine,
            &[Arg::literal(mode.to_owned())],
        ),
        Style::default().fg(palette.muted),
    ))];
    if state.permission_rules.is_empty() {
        lines.push(Line::from(Span::styled(
            text(state.locale, Text::EmptyList),
            Style::default().fg(palette.muted),
        )));
    }
    for (index, rule) in state.permission_rules.iter().enumerate() {
        let marker = if index == selected {
            POINTER_ACTIVE
        } else {
            POINTER_NONE
        };
        let id = rule
            .get("id")
            .and_then(|value| value.as_str())
            .unwrap_or(UNKNOWN_FIELD);
        let effect = rule
            .get("effect")
            .and_then(|value| value.as_str())
            .unwrap_or(UNKNOWN_FIELD);
        let subject = rule
            .get("subject")
            .map(serde_json::Value::to_string)
            .unwrap_or_default();
        lines.push(Line::from(Span::styled(
            truncate(
                &format!("{marker}{id} [{effect}] {subject}"),
                max_width,
                ELLIPSIS,
            ),
            selected_style(palette, index == selected),
        )));
    }
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        text(state.locale, Text::RulesHint),
        Style::default().fg(palette.muted),
    )));
    render_popup(
        frame,
        area,
        text(state.locale, Text::RulesTitle),
        lines,
        palette,
    );
}
