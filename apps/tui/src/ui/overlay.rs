//! 模态浮层装配：浮层几何与分发入口。
//!
//! 目录内分工：本文件只负责「哪种浮层 → 哪个渲染器」的分发与共用绘制原语
//! （居中遮罩、边框、选中样式）；具体浮层渲染拆分到
//! `overlay_dialogs`（帮助 / 转录 / 审批 / 冲突）、`overlay_pickers`
//! （命令面板与各类选择器）、`overlay_question`（提问表单）、
//! `overlay_extra`（Inbox / 检查点 / 搜索 / 面板 / 设置等）与
//! `overlay_terminal`（终端面板）。

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::app::state::{AppState, Overlay};
use crate::theme::Palette;

use super::{
    overlay_backtrack, overlay_catalog, overlay_dialogs, overlay_extra, overlay_pickers,
    overlay_settings, overlay_statusline, overlay_terminal,
};

/// 绘制当前浮层。
pub fn draw(frame: &mut Frame, state: &AppState, overlay: &Overlay, palette: Palette) {
    match overlay {
        Overlay::Help => overlay_dialogs::draw_help(frame, state, palette),
        Overlay::Transcript { scroll } => {
            overlay_dialogs::draw_transcript(frame, state, *scroll, palette);
        }
        Overlay::CommandPalette { query, selected } => {
            overlay_pickers::draw_command_palette(frame, state, query, *selected, palette);
        }
        Overlay::SessionPicker { query, selected } => {
            overlay_pickers::draw_session_picker(frame, state, query, *selected, palette);
        }
        Overlay::ModelPicker { selected } => {
            overlay_pickers::draw_model_picker(frame, state, *selected, palette);
        }
        Overlay::ModePicker { selected } => {
            overlay_pickers::draw_mode_picker(frame, state, *selected, palette);
        }
        Overlay::AgentPicker { selected } => {
            overlay_pickers::draw_agent_picker(frame, state, *selected, palette);
        }
        Overlay::Approval {
            approval,
            explain,
            selected,
        } => overlay_dialogs::draw_approval(
            frame,
            state,
            approval,
            explain.as_deref(),
            *selected,
            palette,
        ),
        Overlay::Question(form) => {
            super::overlay_question::draw_question(frame, state, form, palette);
        }
        Overlay::Conflict {
            controller,
            selected,
        } => overlay_dialogs::draw_conflict(frame, state, controller, *selected, palette),
        Overlay::Inbox { selected } => {
            overlay_extra::draw_inbox(frame, state, *selected, palette);
        }
        Overlay::Checkpoints { selected } => {
            overlay_extra::draw_checkpoints(frame, state, *selected, palette);
        }
        Overlay::CheckpointPreview { preview, selected } => {
            overlay_extra::draw_checkpoint_preview(frame, state, preview, *selected, palette);
        }
        Overlay::Search {
            query,
            matches,
            selected,
        } => overlay_extra::draw_search(frame, state, query, matches, *selected, palette),
        Overlay::Panel { kind, selected } => {
            overlay_extra::draw_panel(frame, state, *kind, *selected, palette);
        }
        Overlay::ThemePicker { selected } => {
            overlay_settings::draw_theme_picker(frame, state, *selected, palette);
        }
        Overlay::Rules { selected } => {
            overlay_settings::draw_rules(frame, state, *selected, palette);
        }
        Overlay::Settings { tab, selected } => {
            overlay_settings::draw_settings(frame, state, *tab, *selected, palette);
        }
        Overlay::Terminal => overlay_terminal::draw(frame, state, palette),
        Overlay::TextOutput {
            title,
            lines,
            scroll,
        } => overlay_settings::draw_text_output(frame, state, *title, lines, *scroll, palette),
        Overlay::Prompt(prompt) => {
            overlay_settings::draw_prompt(frame, state, prompt, palette);
        }
        Overlay::Statusline { items, selected } => {
            overlay_statusline::draw_statusline(frame, state, items, *selected, palette);
        }
        Overlay::Backtrack { selected } => {
            overlay_backtrack::draw_backtrack(frame, state, *selected, palette);
        }
        Overlay::Catalog { kind, selected } => {
            overlay_catalog::draw_catalog(frame, state, *kind, *selected, palette);
        }
    }
}

/// 计算居中浮层几何（不小于终端可用区域）。
pub(super) fn popup(area: Rect, desired_width: u16, desired_height: u16) -> Rect {
    let width = desired_width.min(area.width.saturating_sub(2)).max(10);
    let height = desired_height.min(area.height.saturating_sub(2)).max(3);
    let x = area.x + (area.width.saturating_sub(width)) / 2;
    let y = area.y + (area.height.saturating_sub(height)) / 2;
    Rect::new(x, y, width, height)
}

/// 渲染带边框的浮层容器。
pub(super) fn render_popup(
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

/// 选中行样式。
pub(super) fn selected_style(palette: Palette, selected: bool) -> Style {
    if selected {
        Style::default()
            .fg(palette.accent)
            .bg(palette.selection_bg)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(palette.fg)
    }
}
