//! T3 浮层渲染：主题选择器、权限规则、设置页、单行输入与文本输出。

use ratatui::Frame;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::app::overlay_state::SettingsTab;
use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::{Palette, ThemeMode};
use crate::ui::overlay::{popup, render_popup, selected_style};
use crate::ui::text::{ELLIPSIS, POINTER_ACTIVE, POINTER_NONE, truncate};

/// 绘制主题选择器。
pub fn draw_theme_picker(frame: &mut Frame, state: &AppState, selected: usize, palette: Palette) {
    let area = popup(frame.area(), 44, 12);
    let mut lines = Vec::new();
    for (index, mode) in ThemeMode::ALL.iter().enumerate() {
        let marker = if index == selected {
            POINTER_ACTIVE
        } else {
            POINTER_NONE
        };
        let current = if *mode == state.theme { " ●" } else { "" };
        lines.push(Line::from(Span::styled(
            format!("{marker}{}{current}", mode.name()),
            selected_style(palette, index == selected),
        )));
    }
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        text(state.locale, Text::ThemePickerHint),
        Style::default().fg(palette.muted),
    )));
    render_popup(
        frame,
        area,
        text(state.locale, Text::ThemePickerTitle),
        lines,
        palette,
    );
}

/// 绘制权限规则页。
pub fn draw_rules(frame: &mut Frame, state: &AppState, selected: usize, palette: Palette) {
    let area = popup(frame.area(), 80, 22);
    let max_width = area.width.saturating_sub(4) as usize;
    let mut lines = vec![Line::from(Span::styled(
        format!(
            "mode: {}",
            state
                .active
                .as_ref()
                .map(|active| active.permission_mode.as_str())
                .unwrap_or("-")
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
            .unwrap_or("?");
        let effect = rule
            .get("effect")
            .and_then(|value| value.as_str())
            .unwrap_or("?");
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

/// 绘制设置页。
pub fn draw_settings(
    frame: &mut Frame,
    state: &AppState,
    tab: SettingsTab,
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), 80, 24);
    let max_width = area.width.saturating_sub(4) as usize;
    let tabs = [SettingsTab::Local, SettingsTab::Core, SettingsTab::Keymap];
    let tab_labels = [
        Text::SettingsTabLocal,
        Text::SettingsTabCore,
        Text::SettingsTabKeymap,
    ];
    let mut header: Vec<Span<'static>> = Vec::new();
    for (index, item) in tabs.iter().enumerate() {
        let label = text(state.locale, tab_labels[index]);
        let style = if *item == tab {
            Style::default()
                .fg(palette.accent)
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        } else {
            Style::default().fg(palette.muted)
        };
        header.push(Span::styled(format!(" {label} "), style));
    }
    let mut lines = vec![Line::from(header), Line::default()];
    match tab {
        SettingsTab::Local => {
            for index in 0..8 {
                let marker = if index == selected {
                    POINTER_ACTIVE
                } else {
                    POINTER_NONE
                };
                let label = text(
                    state.locale,
                    crate::app::keys_settings::local_setting_label(index),
                );
                let value = crate::app::keys_settings::local_setting_value(state, index);
                lines.push(Line::from(Span::styled(
                    truncate(&format!("{marker}{label}: {value}"), max_width, ELLIPSIS),
                    selected_style(palette, index == selected),
                )));
            }
        }
        SettingsTab::Core => {
            if state.config_definitions.is_empty() {
                lines.push(Line::from(Span::styled(
                    text(state.locale, Text::EmptyList),
                    Style::default().fg(palette.muted),
                )));
            }
            for (index, definition) in state.config_definitions.iter().enumerate().take(16) {
                let marker = if index == selected {
                    POINTER_ACTIVE
                } else {
                    POINTER_NONE
                };
                let secret = if definition.is_secret_ref {
                    "🔒 "
                } else {
                    ""
                };
                lines.push(Line::from(Span::styled(
                    truncate(
                        &format!(
                            "{marker}{secret}{} [{}]",
                            definition.config_key, definition.category
                        ),
                        max_width,
                        ELLIPSIS,
                    ),
                    selected_style(palette, index == selected),
                )));
            }
        }
        SettingsTab::Keymap => {
            for (index, action) in crate::app::keymap::KeyAction::ALL.iter().enumerate() {
                let marker = if index == selected {
                    POINTER_ACTIVE
                } else {
                    POINTER_NONE
                };
                let binding = state
                    .keymap
                    .binding_of(*action)
                    .map(crate::app::keymap::binding_to_string)
                    .unwrap_or_default();
                lines.push(Line::from(Span::styled(
                    format!("{marker}{}: {binding}", action.name()),
                    selected_style(palette, index == selected),
                )));
            }
        }
    }
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        text(state.locale, Text::SettingsHint),
        Style::default().fg(palette.muted),
    )));
    render_popup(
        frame,
        area,
        text(state.locale, Text::SettingsTitle),
        lines,
        palette,
    );
}

/// 绘制单行输入浮层。
pub fn draw_prompt(
    frame: &mut Frame,
    state: &AppState,
    prompt: &crate::app::overlay_state::PromptState,
    palette: Palette,
) {
    let area = popup(frame.area(), 72, 8);
    let title = text(state.locale, prompt.title);
    let lines = vec![
        Line::from(Span::styled(
            format!("{}▏", prompt.value),
            Style::default().fg(palette.fg),
        )),
        Line::default(),
        Line::from(Span::styled(
            text(state.locale, Text::PromptHint),
            Style::default().fg(palette.muted),
        )),
    ];
    render_popup(frame, area, title, lines, palette);
    let cursor_x = area
        .x
        .saturating_add(2)
        .saturating_add(crate::ui::text::display_width(&prompt.value) as u16);
    let cursor_y = area.y.saturating_add(1);
    frame.set_cursor_position((cursor_x, cursor_y));
}

/// 绘制文本输出查看器。
pub fn draw_text_output(
    frame: &mut Frame,
    state: &AppState,
    title: Text,
    lines: &[String],
    scroll: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), 86, 24);
    let max_width = area.width.saturating_sub(4) as usize;
    let max_lines = area.height.saturating_sub(5) as usize;
    let clamp_scroll = scroll.min(lines.len().saturating_sub(1));
    let visible: Vec<Line> = lines
        .iter()
        .skip(clamp_scroll)
        .take(max_lines)
        .map(|line| {
            Line::from(Span::styled(
                truncate(line, max_width, ELLIPSIS),
                Style::default().fg(palette.fg),
            ))
        })
        .collect();
    let mut body = visible;
    body.push(Line::default());
    body.push(Line::from(Span::styled(
        text(state.locale, Text::TextOutputHint),
        Style::default().fg(palette.muted),
    )));
    render_popup(frame, area, text(state.locale, title), body, palette);
}
