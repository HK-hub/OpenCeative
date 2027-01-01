//! 对话框类浮层渲染：帮助、转录 pager、工具审批与控制权冲突。
//!
//! 共用绘制原语（居中遮罩、边框、选中样式）来自 `overlay` 模块。

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::app::commands::COMMANDS;
use crate::app::state::AppState;
use crate::i18n::{Arg, Text, text, text_with};
use crate::theme::Palette;
use crate::ui::chat::transcript_lines;
use crate::ui::text::wrap_text;

use super::overlay::{popup, render_popup, selected_style};

pub(super) fn draw_help(frame: &mut Frame, state: &AppState, palette: Palette) {
    let area = popup(frame.area(), 74, 22);
    let mut lines = vec![
        Line::from(Span::styled(
            text(state.locale, Text::HelpLineComposer),
            Style::default().fg(palette.fg),
        )),
        Line::from(Span::styled(
            text(state.locale, Text::HelpLineNavigation),
            Style::default().fg(palette.fg),
        )),
        Line::from(Span::styled(
            text(state.locale, Text::HelpLineEditing),
            Style::default().fg(palette.fg),
        )),
        Line::default(),
        Line::from(Span::styled(
            text(state.locale, Text::Help),
            Style::default().fg(palette.accent),
        )),
    ];
    for command in COMMANDS {
        lines.push(Line::from(vec![
            Span::styled(
                format!("  /{:<12}", command.name),
                Style::default().fg(palette.accent),
            ),
            Span::raw(command.description(state.locale)),
        ]));
    }
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        text(state.locale, Text::HelpCloseHint),
        Style::default().fg(palette.muted),
    )));
    render_popup(frame, area, text(state.locale, Text::Help), lines, palette);
}

pub(super) fn draw_transcript(
    frame: &mut Frame,
    state: &AppState,
    scroll: usize,
    palette: Palette,
) {
    let area = Rect::new(
        frame.area().x + 1,
        frame.area().y + 1,
        frame.area().width.saturating_sub(2),
        frame.area().height.saturating_sub(2),
    );
    let lines = transcript_lines(state, area.width.saturating_sub(2) as usize);
    let height = area.height.saturating_sub(2) as usize;
    let max_scroll = lines.len().saturating_sub(height);
    let offset = scroll.min(max_scroll);
    let visible: Vec<Line> = lines.into_iter().skip(offset).take(height).collect();
    render_popup(
        frame,
        area,
        text(state.locale, Text::TranscriptTitle),
        visible,
        palette,
    );
}

pub(super) fn draw_approval(
    frame: &mut Frame,
    state: &AppState,
    approval: &oc_protocol::ApprovalRequest,
    explain: Option<&str>,
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), 76, 14);
    let max_width = area.width.saturating_sub(4) as usize;
    let mut lines = Vec::new();
    lines.push(Line::from(Span::styled(
        text_with(
            state.locale,
            Text::ApprovalRiskLine,
            &[
                Arg::literal(format!("{:?}", approval.risk)),
                Arg::literal(approval.tool_call_id.clone()),
            ],
        ),
        Style::default().fg(palette.muted),
    )));
    for part in wrap_text(&approval.summary, max_width).into_iter().take(3) {
        lines.push(Line::from(part));
    }
    if let Some(explain) = explain {
        for part in wrap_text(explain, max_width).into_iter().take(2) {
            lines.push(Line::from(Span::styled(
                part,
                Style::default().fg(palette.muted),
            )));
        }
    }
    lines.push(Line::default());
    let options = [
        format!("1  {}", text(state.locale, Text::AllowOnce)),
        format!("2  {}", text(state.locale, Text::AllowSession)),
        format!("3  {}", text(state.locale, Text::Deny)),
        format!("4  {}", text(state.locale, Text::ApprovalAllowAlways)),
    ];
    for (index, label) in options.iter().enumerate() {
        let marker = if index == selected { "▸ " } else { "  " };
        lines.push(Line::from(Span::styled(
            format!("{marker}{label}"),
            selected_style(palette, index == selected),
        )));
    }
    if let Some(remaining) = approval_remaining(approval.expires_at_ms) {
        lines.push(Line::from(Span::styled(
            format!("{}: {remaining}", text(state.locale, Text::ApprovalExpires)),
            Style::default().fg(palette.warning),
        )));
    }
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        text(state.locale, Text::ApprovalHint),
        Style::default().fg(palette.muted),
    )));
    render_popup(
        frame,
        area,
        text(state.locale, Text::ApprovalTitle),
        lines,
        palette,
    );
}

/// 审批剩余有效时间（秒）；无过期时间或已过期时返回 `None`/过期文案。
fn approval_remaining(expires_at_ms: Option<u64>) -> Option<String> {
    let expires_at_ms = expires_at_ms?;
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_millis() as u64)
        .unwrap_or_default();
    if expires_at_ms <= now_ms {
        return Some("0s".to_owned());
    }
    Some(format!("{}s", (expires_at_ms - now_ms) / 1_000))
}

pub(super) fn draw_conflict(
    frame: &mut Frame,
    state: &AppState,
    controller: &oc_protocol::SessionController,
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), 66, 12);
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
        let marker = if index == selected { "▸ " } else { "  " };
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
