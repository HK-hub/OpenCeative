//! 输入框、补全弹层与提示行渲染（状态栏见 `status_bar`）。

use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::app::state::{AppState, CompletionKind};
use crate::i18n::{Arg, Text, text, text_with};
use crate::theme::Palette;
use crate::ui::text::{ELLIPSIS, display_width, truncate, wrap_text};

const MAX_COMPOSER_LINES: usize = 6;
const COMPLETION_MAX_ITEMS: usize = 8;

/// 输入框所需高度（含边框）。
pub fn composer_height(state: &AppState, width: u16) -> u16 {
    let inner = width.saturating_sub(4).max(1) as usize;
    let content = if state.composer.text.is_empty() {
        text(state.locale, Text::ComposerPlaceholder)
    } else {
        state.composer.text.as_str()
    };
    let lines = wrap_text(content, inner).len().min(MAX_COMPOSER_LINES);
    (lines as u16).saturating_add(2).max(3)
}

/// 绘制输入框并返回光标屏幕位置。
pub fn draw_composer(
    frame: &mut Frame,
    state: &AppState,
    area: Rect,
    palette: Palette,
) -> Option<Position> {
    let mut block =
        Block::bordered().border_style(Style::default().fg(if state.overlay.is_none() {
            palette.border
        } else {
            palette.muted
        }));
    if let Some(title) = composer_title(state) {
        block = block.title(title);
    }
    let inner_width = area.width.saturating_sub(2).max(1) as usize;
    let inner_height = area.height.saturating_sub(2).max(1) as usize;
    let empty = state.composer.text.is_empty();
    let content = if empty {
        text(state.locale, Text::ComposerPlaceholder)
    } else {
        state.composer.text.as_str()
    };
    let wrapped = wrap_text(content, inner_width);
    let cursor_info = if empty {
        None
    } else {
        cursor_line_column(&state.composer.text, state.composer.cursor, inner_width)
    };
    let start = cursor_info
        .map(|(line, _)| line.saturating_sub(inner_height.saturating_sub(1)))
        .unwrap_or_else(|| wrapped.len().saturating_sub(inner_height));
    let visible: Vec<Line> = wrapped
        .into_iter()
        .skip(start)
        .take(inner_height)
        .map(|line| {
            if empty {
                Line::from(Span::styled(line, Style::default().fg(palette.muted)))
            } else {
                Line::from(line)
            }
        })
        .collect();
    frame.render_widget(Paragraph::new(visible).block(block), area);
    if state.overlay.is_some() {
        return None;
    }
    let (line, column) = cursor_info?;
    let x = area.x.saturating_add(1).saturating_add(column as u16);
    let y = area
        .y
        .saturating_add(1)
        .saturating_add(line.saturating_sub(start) as u16);
    Some(Position::new(
        x.min(area.x + area.width.saturating_sub(2)),
        y.min(area.y + area.height.saturating_sub(2)),
    ))
}

fn cursor_line_column(text: &str, cursor: usize, width: usize) -> Option<(usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let cursor = cursor.min(chars.len());
    let before: String = chars[..cursor].iter().collect();
    let lines = wrap_text(&before, width);
    let line_index = lines.len().saturating_sub(1);
    let column = lines.last().map(|line| display_width(line)).unwrap_or(0);
    Some((line_index, column.min(width.saturating_sub(1))))
}

/// 在对话区底部绘制补全弹层。
pub fn draw_completion(frame: &mut Frame, state: &AppState, chat_area: Rect, palette: Palette) {
    let Some(completion) = state.composer.completion.as_ref() else {
        return;
    };
    if completion.items.is_empty() && !completion.loading {
        return;
    }
    let width = chat_area.width.saturating_sub(4).clamp(20, 72);
    let item_count = completion.items.len().clamp(1, COMPLETION_MAX_ITEMS) as u16;
    let height = (item_count + 2).min(chat_area.height.max(3));
    let x = chat_area.x.saturating_add(2);
    let y = chat_area
        .y
        .saturating_add(chat_area.height.saturating_sub(height));
    let area = Rect::new(x, y, width.min(chat_area.width.saturating_sub(2)), height);
    frame.render_widget(Clear, area);
    let title = match completion.kind {
        CompletionKind::Command => "Commands",
        CompletionKind::File => "Files",
        CompletionKind::Skill => "Skills",
    };
    let block = Block::bordered()
        .border_style(Style::default().fg(palette.border))
        .title(format!(" {title} "));
    let mut lines = Vec::new();
    if completion.loading && completion.items.is_empty() {
        lines.push(Line::from(Span::styled(
            ELLIPSIS,
            Style::default().fg(palette.muted),
        )));
    }
    for (index, item) in completion
        .items
        .iter()
        .take(COMPLETION_MAX_ITEMS)
        .enumerate()
    {
        let selected = index == completion.selected;
        let marker = if selected { "▸ " } else { "  " };
        let label_width = width.saturating_sub(6) as usize;
        let text = format!(
            "{marker}{}",
            truncate(
                &format!("{}  {}", item.label, item.detail),
                label_width,
                ELLIPSIS
            )
        );
        let style = if selected {
            Style::default()
                .fg(palette.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(palette.fg)
        };
        lines.push(Line::from(Span::styled(text, style)));
    }
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

/// 绘制轻量提示行。
pub fn draw_notice(frame: &mut Frame, state: &AppState, area: Rect, palette: Palette) {
    let Some(notice) = state.notice.as_ref() else {
        return;
    };
    let rendered = notice.render(state.locale);
    let line = Line::from(Span::styled(
        truncate(&rendered, area.width as usize, ELLIPSIS),
        Style::default().fg(palette.warning),
    ));
    frame.render_widget(Paragraph::new(line), area);
}

/// 输入框标题：vim 模式与待提交附件。
fn composer_title(state: &AppState) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if state.settings.vim_mode {
        let mode = match state.vim.mode {
            crate::app::vim::VimMode::Insert => "INSERT",
            crate::app::vim::VimMode::Normal => "NORMAL",
        };
        parts.push(format!(" VIM·{mode} "));
    }
    if !state.composer.attachments.is_empty() {
        parts.push(text_with(
            state.locale,
            Text::AttachmentCount,
            &[Arg::literal(state.composer.attachments.len().to_string())],
        ));
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
    }
}
