//! 用量与账单浮层（`/usage`、`/cost`）：持久化 token/成本汇总与分模型明细。

use ratatui::Frame;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::Palette;
use crate::ui::modal::health::{close_hint, push_pair};
use crate::ui::modal::popup::{popup, render_popup};
use crate::ui::text::{ELLIPSIS, truncate};

/// 用量浮层期望宽度。
const USAGE_WIDTH: u16 = 78;
/// 用量浮层期望高度。
const USAGE_HEIGHT: u16 = 22;
/// 边框占用的列数。
const BORDER_COLUMNS: u16 = 4;
/// 单个模型明细最多展示行数。
const MAX_MODEL_ROWS: usize = 8;
/// micro-USD 到 USD 的换算基数。
const MICROS_PER_USD: f64 = 1_000_000.0;

/// 绘制用量与账单浮层。
pub(crate) fn draw_usage(
    frame: &mut Frame,
    state: &AppState,
    usage: &oc_protocol::RuntimeCostResult,
    palette: Palette,
) {
    let area = popup(frame.area(), USAGE_WIDTH, USAGE_HEIGHT);
    let max_width = area.width.saturating_sub(BORDER_COLUMNS) as usize;
    let locale = state.locale;
    let mut lines = Vec::new();
    if let Some(active) = state.active.as_ref() {
        push_pair(
            &mut lines,
            text(locale, Text::LabelSession),
            &active.session.id,
            palette,
        );
    }
    push_pair(
        &mut lines,
        text(locale, Text::LabelRequests),
        &usage.requests.to_string(),
        palette,
    );
    push_pair(
        &mut lines,
        text(locale, Text::LabelInputTokens),
        &usage.input_tokens.to_string(),
        palette,
    );
    push_pair(
        &mut lines,
        text(locale, Text::LabelOutputTokens),
        &usage.output_tokens.to_string(),
        palette,
    );
    push_pair(
        &mut lines,
        text(locale, Text::LabelCacheTokens),
        &format!("{} / {}", usage.cache_read_tokens, usage.cache_write_tokens),
        palette,
    );
    push_pair(
        &mut lines,
        text(locale, Text::StatusItemCost),
        &format_cost(usage.total_cost_micros),
        palette,
    );
    if !usage.by_model.is_empty() {
        lines.push(Line::default());
        lines.push(Line::from(Span::styled(
            text(locale, Text::LabelModel),
            Style::default().fg(palette.accent),
        )));
        for model in usage.by_model.iter().take(MAX_MODEL_ROWS) {
            let body = format!(
                "  {} · {} req · in {} · out {} · {}",
                model.model,
                model.requests,
                model.input_tokens,
                model.output_tokens,
                format_cost(model.total_cost_micros)
            );
            lines.push(Line::from(Span::styled(
                truncate(&body, max_width, ELLIPSIS),
                Style::default().fg(palette.fg),
            )));
        }
    }
    lines.push(Line::default());
    lines.push(close_hint(state, palette));
    render_popup(frame, area, text(locale, Text::UsageTitle), lines, palette);
}

/// 把 micro-USD 格式化为美元金额（4 位小数）。
pub(crate) fn format_cost(micros: u64) -> String {
    format!("${:.4}", micros as f64 / MICROS_PER_USD)
}
