//! 运行诊断浮层（`/doctor`）：连接状态与 Core 健康快照。

use ratatui::Frame;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::app::state::{AppState, ConnectionStatus};
use crate::i18n::{Text, text};
use crate::theme::Palette;
use crate::ui::modal::popup::{popup, render_popup};

/// 诊断浮层期望宽度。
const HEALTH_WIDTH: u16 = 72;
/// 诊断浮层期望高度。
const HEALTH_HEIGHT: u16 = 14;
/// 布尔值为真时的语言无关标记。
const FLAG_ON: &str = "✓";
/// 布尔值为假时的语言无关标记。
const FLAG_OFF: &str = "✗";

/// 绘制运行诊断浮层。
pub(crate) fn draw_health(
    frame: &mut Frame,
    state: &AppState,
    health: &oc_protocol::HealthResult,
    palette: Palette,
) {
    let area = popup(frame.area(), HEALTH_WIDTH, HEALTH_HEIGHT);
    let locale = state.locale;
    let mut lines = Vec::new();
    push_pair(
        &mut lines,
        text(locale, Text::StatusItemConnection),
        connection_label(state),
        palette,
    );
    push_pair(
        &mut lines,
        text(locale, Text::LabelCoreStatus),
        &format!("{:?}", health.status),
        palette,
    );
    push_pair(
        &mut lines,
        text(locale, Text::LabelDatabase),
        flag(health.database_ready),
        palette,
    );
    push_pair(
        &mut lines,
        text(locale, Text::StatusItemSessionTitle),
        &health.session_count.to_string(),
        palette,
    );
    push_pair(
        &mut lines,
        text(locale, Text::LabelSandbox),
        flag(health.sandboxed),
        palette,
    );
    push_pair(
        &mut lines,
        text(locale, Text::LabelExecutionEnv),
        &health.execution_environment,
        palette,
    );
    if let Some(message) = state.connection_message.as_deref() {
        lines.push(Line::from(Span::styled(
            message.to_owned(),
            Style::default().fg(palette.warning),
        )));
    }
    lines.push(Line::default());
    lines.push(close_hint(state, palette));
    render_popup(frame, area, text(locale, Text::DoctorTitle), lines, palette);
}

/// 连接状态对应的本地化文案。
fn connection_label(state: &AppState) -> &'static str {
    match state.connection {
        ConnectionStatus::Starting => text(state.locale, Text::Connecting),
        ConnectionStatus::Connected => text(state.locale, Text::Connected),
        ConnectionStatus::Reconnecting => text(state.locale, Text::Reconnecting),
        ConnectionStatus::Failed => text(state.locale, Text::Failed),
    }
}

/// 布尔值标记（符号本身语言无关，避免为布尔值引入文案键）。
fn flag(value: bool) -> &'static str {
    if value { FLAG_ON } else { FLAG_OFF }
}

/// 追加「标签: 值」行。
pub(crate) fn push_pair(
    lines: &mut Vec<Line<'static>>,
    label: &str,
    value: &str,
    palette: Palette,
) {
    lines.push(Line::from(vec![
        Span::styled(format!("{label}: "), Style::default().fg(palette.muted)),
        Span::styled(value.to_owned(), Style::default().fg(palette.fg)),
    ]));
}

/// 只读浮层底部关闭提示行。
pub(crate) fn close_hint(state: &AppState, palette: Palette) -> Line<'static> {
    Line::from(Span::styled(
        text(state.locale, Text::HelpCloseHint),
        Style::default().fg(palette.muted),
    ))
}
