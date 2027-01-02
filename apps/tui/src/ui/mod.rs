//! TUI 渲染入口：主布局、浮层与光标定位。

pub mod chat;
pub mod composer;
pub mod diff;
pub mod footer;
pub mod highlight;
pub mod markdown;
pub mod modal;
pub mod screen_reader;
pub mod sidebar;
mod status_bar;
mod status_items;
pub mod tabs;
pub mod text;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout};

use crate::app::state::AppState;
use crate::theme::Palette;

const SIDEBAR_WIDTH: u16 = 28;
const MIN_SIDEBAR_TERMINAL_WIDTH: u16 = 72;

/// 绘制整个界面。
pub fn draw(frame: &mut Frame, state: &AppState) {
    if state.settings.screen_reader {
        screen_reader::draw(frame, state);
        return;
    }
    let palette = Palette::for_mode(state.theme);
    let area = frame.area();
    let show_sidebar = !state.sidebar_collapsed && area.width >= MIN_SIDEBAR_TERMINAL_WIDTH;
    let main_area = if show_sidebar {
        let columns =
            Layout::horizontal([Constraint::Length(SIDEBAR_WIDTH), Constraint::Min(0)]).split(area);
        sidebar::draw(frame, state, columns[0], palette);
        columns[1]
    } else {
        area
    };
    let notice_height: u16 = u16::from(state.notice.is_some());
    let tabs_height: u16 = u16::from(state.tabs.len() > 1);
    let composer_height = composer::composer_height(state, main_area.width);
    let rows = Layout::vertical([
        Constraint::Length(tabs_height),
        Constraint::Min(3),
        Constraint::Length(notice_height),
        Constraint::Length(composer_height),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .split(main_area);
    if tabs_height == 1 {
        tabs::draw(frame, state, rows[0], palette);
    }
    chat::draw(frame, state, rows[1], palette);
    if notice_height == 1 {
        composer::draw_notice(frame, state, rows[2], palette);
    }
    let cursor = composer::draw_composer(frame, state, rows[3], palette);
    composer::draw_completion(frame, state, rows[1], palette);
    footer::draw_footer(frame, state, rows[4], palette);
    status_bar::draw_status(frame, state, rows[5], palette);
    if let Some(overlay) = state.overlay.as_ref() {
        modal::draw(frame, state, overlay, palette);
    }
    if let Some(position) = cursor {
        frame.set_cursor_position(position);
    }
}
