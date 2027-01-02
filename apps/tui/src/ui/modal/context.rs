//! 上下文与统计浮层（`/context`）：会话摘要、模型窗口与配置窗口。

use ratatui::Frame;
use ratatui::text::{Line, Span};

use crate::app::modal::ContextView;
use crate::app::state::AppState;
use crate::i18n::{Arg, Text, text, text_with};
use crate::theme::Palette;
use crate::ui::modal::health::{close_hint, push_pair};
use crate::ui::modal::popup::{popup, render_popup};

/// 上下文浮层期望宽度。
const CONTEXT_WIDTH: u16 = 78;
/// 上下文浮层期望高度。
const CONTEXT_HEIGHT: u16 = 18;

/// 绘制上下文与统计浮层。
pub(crate) fn draw_context(
    frame: &mut Frame,
    state: &AppState,
    view: &ContextView,
    palette: Palette,
) {
    let area = popup(frame.area(), CONTEXT_WIDTH, CONTEXT_HEIGHT);
    let locale = state.locale;
    let summary = &view.summary;
    let mut lines = Vec::new();
    push_pair(
        &mut lines,
        text(locale, Text::LabelSession),
        &summary.session_id,
        palette,
    );
    push_pair(
        &mut lines,
        text(locale, Text::LabelWorkspace),
        &summary.cwd,
        palette,
    );
    push_pair(
        &mut lines,
        text(locale, Text::LabelModel),
        &model_label(state),
        palette,
    );
    push_pair(
        &mut lines,
        text(locale, Text::LabelContextWindow),
        &format!(
            "{} / {}",
            window_text(model_window(state)),
            window_text(view.configured_window)
        ),
        palette,
    );
    push_pair(
        &mut lines,
        text(locale, Text::LabelContextUsage),
        &context_usage_text(view, model_window(state)),
        palette,
    );
    push_pair(
        &mut lines,
        text(locale, Text::LabelTokenTotals),
        &format!(
            "{} / {} / {} / {}",
            summary.input_tokens_total,
            summary.output_tokens_total,
            summary.cache_read_tokens_total,
            summary.cache_write_tokens_total
        ),
        palette,
    );
    lines.push(Line::default());
    let args = vec![
        Arg::literal(summary.turns_started.to_string()),
        Arg::literal(summary.turns_completed.to_string()),
        Arg::literal(summary.turns_failed.to_string()),
        Arg::literal(summary.turns_cancelled.to_string()),
        Arg::literal(summary.tool_calls_started.to_string()),
        Arg::literal(summary.tool_calls_completed.to_string()),
        Arg::literal(summary.tool_calls_failed.to_string()),
        Arg::literal(summary.compactions.to_string()),
        Arg::literal(summary.recovery_attempts.to_string()),
        Arg::literal(summary.subagents_started.to_string()),
        Arg::literal(summary.subagents_completed.to_string()),
    ];
    lines.push(Line::from(Span::raw(text_with(
        locale,
        Text::ContextStatsLine,
        &args,
    ))));
    lines.push(Line::default());
    lines.push(close_hint(state, palette));
    render_popup(
        frame,
        area,
        text(locale, Text::ContextTitle),
        lines,
        palette,
    );
}

/// 当前会话模型标识；未选择时展示默认标签。
fn model_label(state: &AppState) -> String {
    match state.active.as_ref() {
        Some(active) if !active.model.is_empty() => active.model.clone(),
        _ => text(state.locale, Text::DefaultLabel).to_owned(),
    }
}

/// 当前模型声明的上下文窗口（来自模型目录）。
fn model_window(state: &AppState) -> Option<u64> {
    let active = state.active.as_ref()?;
    let model = active
        .models
        .iter()
        .find(|model| model.id == active.model)?;
    Some(model.capabilities.context_window)
}

/// 窗口值文本；缺失时显示占位符 `-`。
fn window_text(value: Option<u64>) -> String {
    match value {
        Some(tokens) => tokens.to_string(),
        None => "-".to_owned(),
    }
}

/// 上下文占用文本：优先使用 Provider 上报的最近输入 token 与模型窗口，
/// 无窗口数据时只展示真实 token，不伪造百分比。
fn context_usage_text(view: &ContextView, model_window: Option<u64>) -> String {
    let used = view.summary.last_context_tokens;
    let window = view
        .configured_window
        .or(model_window)
        .filter(|value| *value > 0);
    match window {
        Some(window) if used > 0 => {
            let percent = (used as u128 * 100) / window as u128;
            format!("{used} / {window} ({percent}%)")
        }
        Some(window) => format!("0 / {window}"),
        None if used > 0 => used.to_string(),
        None => "-".to_owned(),
    }
}
