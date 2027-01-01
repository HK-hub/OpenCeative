//! 模型选择器：模型、Provider 与每百万 token 输入/输出单价。

use ratatui::Frame;

use crate::app::state::AppState;
use crate::i18n::Text;
use crate::theme::Palette;
use crate::ui::modal::picker::shared::push_picker;
use crate::ui::modal::popup::{popup, render_popup};

/// 模型选择器期望宽度。
const PICKER_WIDTH: u16 = 74;
/// 模型选择器期望高度。
const PICKER_HEIGHT: u16 = 18;
/// 边框占用的列数。
const BORDER_COLUMNS: u16 = 4;

/// 绘制模型选择器。
pub(crate) fn draw_model_picker(
    frame: &mut Frame,
    state: &AppState,
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), PICKER_WIDTH, PICKER_HEIGHT);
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
        area.width.saturating_sub(BORDER_COLUMNS) as usize,
        state.locale,
        palette,
    );
    render_popup(
        frame,
        area,
        crate::i18n::text(state.locale, Text::ModelPicker),
        lines,
        palette,
    );
}
