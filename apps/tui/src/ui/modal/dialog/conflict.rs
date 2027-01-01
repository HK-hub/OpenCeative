//! 控制权冲突浮层：当前持有者信息与接管 / 只读 / 取消三选一。

use ratatui::Frame;
use ratatui::text::{Line, Span};

use crate::app::state::AppState;
use crate::i18n::{Arg, Text, text, text_with};
use crate::theme::Palette;
use crate::ui::modal::popup::{popup, render_popup, selected_style};
use crate::ui::text::{POINTER_ACTIVE, POINTER_NONE};

/// 冲突浮层期望宽度。
const CONFLICT_WIDTH: u16 = 66;
/// 冲突浮层期望高度。
const CONFLICT_HEIGHT: u16 = 12;

/// 绘制控制权冲突浮层。
pub(crate) fn draw_conflict(
    frame: &mut Frame,
    state: &AppState,
    controller: &oc_protocol::SessionController,
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), CONFLICT_WIDTH, CONFLICT_HEIGHT);
    let mut lines = vec![
        Line::from(text_with(
            state.locale,
            Text::ConflictHolderLine,
            &[
                Arg::literal(controller.client_id.clone()),
                Arg::literal(controller.lease_epoch.to_string()),
            ],
        )),
        Line::default(),
    ];
    let options = [
        text(state.locale, Text::Takeover),
        text(state.locale, Text::ReadOnly),
        text(state.locale, Text::Cancel),
    ];
    for (index, label) in options.iter().enumerate() {
        let marker = if index == selected {
            POINTER_ACTIVE
        } else {
            POINTER_NONE
        };
        lines.push(Line::from(Span::styled(
            format!("{marker}{label}"),
            selected_style(palette, index == selected),
        )));
    }
    render_popup(
        frame,
        area,
        text(state.locale, Text::ConflictTitle),
        lines,
        palette,
    );
}
