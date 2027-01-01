//! 模式与 Agent 选择器：展示能力包/Agent 描述并切换当前会话。

use ratatui::Frame;

use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::Palette;
use crate::ui::modal::picker::shared::push_picker;
use crate::ui::modal::popup::{popup, render_popup};

/// 模式/Agent 选择器期望宽度。
const PICKER_WIDTH: u16 = 70;
/// 模式/Agent 选择器期望高度。
const PICKER_HEIGHT: u16 = 16;
/// 边框占用的列数。
const BORDER_COLUMNS: u16 = 4;

/// 绘制模式选择器。
pub(crate) fn draw_mode_picker(
    frame: &mut Frame,
    state: &AppState,
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), PICKER_WIDTH, PICKER_HEIGHT);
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
        area.width.saturating_sub(BORDER_COLUMNS) as usize,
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

/// 绘制 Agent 选择器。
pub(crate) fn draw_agent_picker(
    frame: &mut Frame,
    state: &AppState,
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), PICKER_WIDTH, PICKER_HEIGHT);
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
        area.width.saturating_sub(BORDER_COLUMNS) as usize,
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
