//! 底栏上下文提示：按当前状态渲染可用动作与键位。

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::app::keymap::{KeyAction, binding_to_string, default_binding};
use crate::app::keys_backtrack::user_messages;
use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::Palette;
use crate::ui::text::{ELLIPSIS, truncate};

/// 提示项之间的分隔符。
const SEPARATOR: &str = " · ";

/// 绘制底栏提示行。
pub fn draw_footer(frame: &mut Frame, state: &AppState, area: Rect, palette: Palette) {
    let hints = footer_hints(state);
    let rendered = hints
        .iter()
        .map(|(binding, key)| format!("{binding} {}", text(state.locale, *key)))
        .collect::<Vec<_>>()
        .join(SEPARATOR);
    let line = Line::from(Span::styled(
        truncate(&rendered, area.width as usize, ELLIPSIS),
        Style::default().fg(palette.muted),
    ));
    frame.render_widget(Paragraph::new(line), area);
}

/// 按状态生成提示项（键位 + 文案键），顺序稳定。
fn footer_hints(state: &AppState) -> Vec<(String, Text)> {
    let busy = state.active.as_ref().is_some_and(|active| active.is_busy());
    let mut hints = vec![
        (
            "Enter".to_owned(),
            if busy {
                Text::FooterQueue
            } else {
                Text::FooterSend
            },
        ),
        ("Shift+Enter".to_owned(), Text::FooterNewline),
    ];
    if busy {
        hints.push(("Esc".to_owned(), Text::FooterCancel));
    }
    if state.composer.completion.is_some() {
        hints.push(("Tab".to_owned(), Text::FooterComplete));
    }
    if !state.composer.history.is_empty() {
        hints.push(("↑/↓".to_owned(), Text::FooterHistory));
    }
    hints.push(("ctrl+z".to_owned(), Text::FooterUndo));
    hints.push(("ctrl+y".to_owned(), Text::FooterYank));
    for (action, key) in [
        (KeyAction::Palette, Text::FooterPalette),
        (KeyAction::Transcript, Text::FooterTranscript),
        (KeyAction::Search, Text::FooterSearch),
        (KeyAction::Inbox, Text::FooterInbox),
        (KeyAction::Settings, Text::FooterSettings),
    ] {
        hints.push((binding(state, action), key));
    }
    if !user_messages(state).is_empty() {
        hints.push(("/backtrack".to_owned(), Text::FooterBacktrack));
    }
    hints.push(("ctrl+c ×2".to_owned(), Text::FooterQuit));
    hints
}

/// 生效键位（无覆盖时回落默认键位）。
fn binding(state: &AppState, action: KeyAction) -> String {
    state
        .keymap
        .binding_of(action)
        .map(binding_to_string)
        .unwrap_or_else(|| default_binding(action).to_owned())
}
