//! 设置页：本地偏好、Core 配置中心与键位覆盖三个标签页。
//!
//! 标签页切换与编辑逻辑位于 `app::keys_settings`，本文件只做状态投影。

use ratatui::Frame;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::app::keymap::{KeyAction, binding_to_string};
use crate::app::keys_settings::{local_setting_label, local_setting_value};
use crate::app::modal::SettingsTab;
use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::Palette;
use crate::ui::modal::popup::{popup, render_popup, selected_style};
use crate::ui::text::{ELLIPSIS, POINTER_ACTIVE, POINTER_NONE, truncate};

/// 设置页期望宽度。
const SETTINGS_WIDTH: u16 = 80;
/// 设置页期望高度。
const SETTINGS_HEIGHT: u16 = 24;
/// 边框占用的列数。
const BORDER_COLUMNS: u16 = 4;
/// 本地偏好条目数。
const LOCAL_SETTING_COUNT: usize = 8;
/// Core 配置最多展示条数。
const MAX_CORE_CONFIGS: usize = 16;
/// 密钥引用标记。
const SECRET_MARK: &str = "🔒 ";

/// 绘制设置页。
pub(crate) fn draw_settings(
    frame: &mut Frame,
    state: &AppState,
    tab: SettingsTab,
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), SETTINGS_WIDTH, SETTINGS_HEIGHT);
    let max_width = area.width.saturating_sub(BORDER_COLUMNS) as usize;
    let mut lines = vec![tab_header(state, tab, palette), Line::default()];
    match tab {
        SettingsTab::Local => push_local_settings(&mut lines, state, selected, max_width, palette),
        SettingsTab::Core => push_core_configs(&mut lines, state, selected, max_width, palette),
        SettingsTab::Keymap => push_keymap(&mut lines, state, selected, palette),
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

/// 组装标签栏，当前标签以强调色加粗下划线标识。
fn tab_header(state: &AppState, tab: SettingsTab, palette: Palette) -> Line<'static> {
    let tabs = [
        (SettingsTab::Local, Text::SettingsTabLocal),
        (SettingsTab::Core, Text::SettingsTabCore),
        (SettingsTab::Keymap, Text::SettingsTabKeymap),
    ];
    let mut header: Vec<Span<'static>> = Vec::with_capacity(tabs.len());
    for (candidate, label_key) in tabs {
        let label = text(state.locale, label_key);
        let style = if candidate == tab {
            Style::default()
                .fg(palette.accent)
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        } else {
            Style::default().fg(palette.muted)
        };
        header.push(Span::styled(format!(" {label} "), style));
    }
    Line::from(header)
}

/// 追加本地偏好条目。
fn push_local_settings(
    lines: &mut Vec<Line<'static>>,
    state: &AppState,
    selected: usize,
    max_width: usize,
    palette: Palette,
) {
    for index in 0..LOCAL_SETTING_COUNT {
        let marker = pointer(index == selected);
        let label = text(state.locale, local_setting_label(index));
        let value = local_setting_value(state, index);
        lines.push(Line::from(Span::styled(
            truncate(&format!("{marker}{label}: {value}"), max_width, ELLIPSIS),
            selected_style(palette, index == selected),
        )));
    }
}

/// 追加 Core 配置中心条目；密钥引用只显示标记，不显示明文。
fn push_core_configs(
    lines: &mut Vec<Line<'static>>,
    state: &AppState,
    selected: usize,
    max_width: usize,
    palette: Palette,
) {
    if state.config_definitions.is_empty() {
        lines.push(Line::from(Span::styled(
            text(state.locale, Text::EmptyList),
            Style::default().fg(palette.muted),
        )));
    }
    for (index, definition) in state
        .config_definitions
        .iter()
        .enumerate()
        .take(MAX_CORE_CONFIGS)
    {
        let marker = pointer(index == selected);
        let secret = if definition.is_secret_ref {
            SECRET_MARK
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

/// 追加键位覆盖列表。
fn push_keymap(
    lines: &mut Vec<Line<'static>>,
    state: &AppState,
    selected: usize,
    palette: Palette,
) {
    for (index, action) in KeyAction::ALL.iter().enumerate() {
        let marker = pointer(index == selected);
        let binding = state
            .keymap
            .binding_of(*action)
            .map(binding_to_string)
            .unwrap_or_default();
        lines.push(Line::from(Span::styled(
            format!("{marker}{}: {binding}", action.name()),
            selected_style(palette, index == selected),
        )));
    }
}

/// 列表指针常量包装，避免各分支重复三元表达式。
fn pointer(selected: bool) -> &'static str {
    if selected {
        POINTER_ACTIVE
    } else {
        POINTER_NONE
    }
}
