//! 工具审批浮层：风险摘要、规则解释、四档动作与过期倒计时。

use ratatui::Frame;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::app::state::AppState;
use crate::i18n::{Arg, Text, text, text_with};
use crate::theme::Palette;
use crate::ui::modal::popup::{popup, render_popup, selected_style};
use crate::ui::text::{POINTER_ACTIVE, POINTER_NONE, wrap_text};

/// 审批浮层期望宽度。
const APPROVAL_WIDTH: u16 = 76;
/// 审批浮层期望高度。
const APPROVAL_HEIGHT: u16 = 14;
/// 工具摘要最多展示行数。
const SUMMARY_MAX_LINES: usize = 3;
/// 规则解释最多展示行数。
const EXPLAIN_MAX_LINES: usize = 2;
/// 毫秒到秒的换算基数。
const MS_PER_SECOND: u64 = 1_000;

/// 绘制审批浮层。
pub(crate) fn draw_approval(
    frame: &mut Frame,
    state: &AppState,
    approval: &oc_protocol::ApprovalRequest,
    explain: Option<&str>,
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), APPROVAL_WIDTH, APPROVAL_HEIGHT);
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
    for part in wrap_text(&approval.summary, max_width)
        .into_iter()
        .take(SUMMARY_MAX_LINES)
    {
        lines.push(Line::from(part));
    }
    if let Some(explain) = explain {
        for part in wrap_text(explain, max_width)
            .into_iter()
            .take(EXPLAIN_MAX_LINES)
        {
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

/// 审批剩余有效时间（秒）；无过期时间时返回 `None`，已过期返回 `0s`。
fn approval_remaining(expires_at_ms: Option<u64>) -> Option<String> {
    let expires_at_ms = expires_at_ms?;
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_millis() as u64)
        .unwrap_or_default();
    if expires_at_ms <= now_ms {
        return Some("0s".to_owned());
    }
    Some(format!("{}s", (expires_at_ms - now_ms) / MS_PER_SECOND))
}
