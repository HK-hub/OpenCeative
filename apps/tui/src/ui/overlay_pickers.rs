//! 列表类浮层渲染：命令面板与会话 / 模型 / 模式 / Agent 选择器。
//!
//! 共用绘制原语来自 `overlay` 模块；提问表单见 `overlay_question`。

use ratatui::Frame;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::app::commands::COMMANDS;
use crate::app::state::AppState;
use crate::i18n::{Locale, Text, text};
use crate::theme::Palette;
use crate::ui::text::{ELLIPSIS, POINTER_ACTIVE, POINTER_NONE, truncate};

use super::overlay::{popup, render_popup, selected_style};

pub(super) fn push_picker(
    lines: &mut Vec<Line>,
    entries: &[(String, String)],
    selected: usize,
    max_width: usize,
    locale: Locale,
    palette: Palette,
) {
    if entries.is_empty() {
        lines.push(Line::from(Span::styled(
            text(locale, Text::EmptyList),
            Style::default().fg(palette.muted),
        )));
        return;
    }
    for (index, (label, detail)) in entries.iter().enumerate() {
        let marker = if index == selected {
            POINTER_ACTIVE
        } else {
            POINTER_NONE
        };
        let text = truncate(&format!("{marker}{label}  {detail}"), max_width, ELLIPSIS);
        lines.push(Line::from(Span::styled(
            text,
            selected_style(palette, index == selected),
        )));
    }
}

pub(super) fn draw_command_palette(
    frame: &mut Frame,
    state: &AppState,
    query: &str,
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), 70, 18);
    let max_width = area.width.saturating_sub(4) as usize;
    let matches: Vec<_> = COMMANDS
        .iter()
        .filter(|command| command.name.contains(query))
        .collect();
    let mut lines = vec![
        Line::from(Span::styled(
            format!("> {query}"),
            Style::default().fg(palette.accent),
        )),
        Line::default(),
    ];
    for (index, command) in matches.iter().take(12).enumerate() {
        let marker = if index == selected {
            POINTER_ACTIVE
        } else {
            POINTER_NONE
        };
        let text = truncate(
            &format!(
                "{marker}/{}  {}",
                command.name,
                command.description(state.locale)
            ),
            max_width,
            ELLIPSIS,
        );
        lines.push(Line::from(Span::styled(
            text,
            selected_style(palette, index == selected),
        )));
    }
    if matches.is_empty() {
        lines.push(Line::from(Span::styled(
            text(state.locale, Text::NoMatchingCommand),
            Style::default().fg(palette.muted),
        )));
    }
    let title = text(state.locale, Text::CommandPaletteTitle);
    render_popup(frame, area, title, lines, palette);
}

pub(super) fn draw_session_picker(
    frame: &mut Frame,
    state: &AppState,
    query: &str,
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), 74, 18);
    let active_id = state
        .active
        .as_ref()
        .map(|active| active.session.id.as_str());
    let sessions = crate::app::keys_overlay::filtered_sessions(state, query);
    let entries: Vec<(String, String)> = sessions
        .iter()
        .map(|session| {
            let mut tags: Vec<&str> = Vec::new();
            if active_id == Some(session.id.as_str()) {
                tags.push(text(state.locale, Text::SessionTagActive));
            }
            if session.parent_session_id.is_some() {
                tags.push(text(state.locale, Text::SessionTagSubagent));
            }
            if session.forked_from_session_id.is_some() {
                tags.push(text(state.locale, Text::SessionTagFork));
            }
            let detail = if tags.is_empty() {
                format!("{} · {}", session.mode, session.id)
            } else {
                format!("[{}] {} · {}", tags.join(","), session.mode, session.id)
            };
            (session.title.clone(), detail)
        })
        .collect();
    let mut lines = vec![Line::from(Span::styled(
        format!("> {query}"),
        Style::default().fg(palette.accent),
    ))];
    if entries.is_empty() {
        lines.push(Line::from(Span::styled(
            text(state.locale, Text::SessionPickerNoMatch),
            Style::default().fg(palette.muted),
        )));
    }
    push_picker(
        &mut lines,
        &entries,
        selected.min(entries.len().saturating_sub(1)),
        area.width.saturating_sub(4) as usize,
        state.locale,
        palette,
    );
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        text(state.locale, Text::SessionPickerHint),
        Style::default().fg(palette.muted),
    )));
    render_popup(
        frame,
        area,
        text(state.locale, Text::SessionPicker),
        lines,
        palette,
    );
}

pub(super) fn draw_model_picker(
    frame: &mut Frame,
    state: &AppState,
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), 74, 18);
    let models = state
        .active
        .as_ref()
        .map(|active| active.models.as_slice())
        .unwrap_or(&[]);
    let entries: Vec<(String, String)> = models
        .iter()
        .map(|model| {
            (
                model.id.clone(),
                format!(
                    "{} · in ${:.2}/M · out ${:.2}/M",
                    model.provider, model.input_cost_per_million, model.output_cost_per_million
                ),
            )
        })
        .collect();
    let mut lines = Vec::new();
    push_picker(
        &mut lines,
        &entries,
        selected.min(entries.len().saturating_sub(1)),
        area.width.saturating_sub(4) as usize,
        state.locale,
        palette,
    );
    render_popup(
        frame,
        area,
        text(state.locale, Text::ModelPicker),
        lines,
        palette,
    );
}

pub(super) fn draw_mode_picker(
    frame: &mut Frame,
    state: &AppState,
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), 70, 16);
    let modes = state
        .active
        .as_ref()
        .map(|active| active.modes.as_slice())
        .unwrap_or(&[]);
    let entries: Vec<(String, String)> = modes
        .iter()
        .map(|mode| (mode.id.clone(), mode.description.clone()))
        .collect();
    let mut lines = Vec::new();
    push_picker(
        &mut lines,
        &entries,
        selected.min(entries.len().saturating_sub(1)),
        area.width.saturating_sub(4) as usize,
        state.locale,
        palette,
    );
    render_popup(
        frame,
        area,
        text(state.locale, Text::ModePicker),
        lines,
        palette,
    );
}

pub(super) fn draw_agent_picker(
    frame: &mut Frame,
    state: &AppState,
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), 70, 16);
    let agents = state
        .active
        .as_ref()
        .map(|active| active.agents.as_slice())
        .unwrap_or(&[]);
    let entries: Vec<(String, String)> = agents
        .iter()
        .map(|agent| (agent.id.clone(), agent.description.clone()))
        .collect();
    let mut lines = Vec::new();
    push_picker(
        &mut lines,
        &entries,
        selected.min(entries.len().saturating_sub(1)),
        area.width.saturating_sub(4) as usize,
        state.locale,
        palette,
    );
    render_popup(
        frame,
        area,
        text(state.locale, Text::AgentPicker),
        lines,
        palette,
    );
}
