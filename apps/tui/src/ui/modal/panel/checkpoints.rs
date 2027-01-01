//! 检查点浮层：检查点选择器与恢复预览（含文件变更与三档恢复动作）。

use ratatui::Frame;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::Palette;
use crate::ui::modal::popup::{popup, render_popup, selected_style};
use crate::ui::text::{ELLIPSIS, POINTER_ACTIVE, POINTER_NONE, truncate};

/// 检查点浮层期望宽度。
const CHECKPOINT_WIDTH: u16 = 78;
/// 检查点浮层期望高度。
const CHECKPOINT_HEIGHT: u16 = 22;
/// 边框占用的列数。
const BORDER_COLUMNS: u16 = 4;
/// 预览中最多列出的文件变更条数。
const MAX_PREVIEW_FILES: usize = 8;
/// 绘制检查点选择器。
pub(crate) fn draw_checkpoints(
    frame: &mut Frame,
    state: &AppState,
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), CHECKPOINT_WIDTH, CHECKPOINT_HEIGHT);
    let max_width = area.width.saturating_sub(BORDER_COLUMNS) as usize;
    let mut lines = Vec::new();
    if state.checkpoints.is_empty() {
        lines.push(Line::from(Span::styled(
            text(state.locale, Text::EmptyList),
            Style::default().fg(palette.muted),
        )));
    }
    for (index, checkpoint) in state.checkpoints.iter().enumerate() {
        let marker = if index == selected {
            POINTER_ACTIVE
        } else {
            POINTER_NONE
        };
        let label = checkpoint.label.as_deref().unwrap_or("-");
        let line = truncate(
            &format!(
                "{marker}#{} {} · {} · files={} · {label}",
                checkpoint.ordinal,
                checkpoint.kind.as_str(),
                checkpoint.workspace_status.as_str(),
                checkpoint.file_count
            ),
            max_width,
            ELLIPSIS,
        );
        lines.push(Line::from(Span::styled(
            line,
            selected_style(palette, index == selected),
        )));
    }
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        text(state.locale, Text::CheckpointsHint),
        Style::default().fg(palette.muted),
    )));
    render_popup(
        frame,
        area,
        text(state.locale, Text::CheckpointsTitle),
        lines,
        palette,
    );
}

/// 绘制检查点恢复预览。
pub(crate) fn draw_checkpoint_preview(
    frame: &mut Frame,
    state: &AppState,
    preview: &oc_protocol::CheckpointPreview,
    selected: usize,
    palette: Palette,
) {
    let area = popup(frame.area(), CHECKPOINT_WIDTH, CHECKPOINT_HEIGHT);
    let max_width = area.width.saturating_sub(BORDER_COLUMNS) as usize;
    let mut lines = Vec::new();
    lines.push(Line::from(Span::styled(
        format!(
            "#{} · messages -{}",
            preview.checkpoint.ordinal, preview.messages_to_hide
        ),
        Style::default().fg(palette.muted),
    )));
    if preview.todos_changed {
        lines.push(Line::from(Span::styled(
            text(state.locale, Text::CheckpointTodosChanged),
            Style::default().fg(palette.warning),
        )));
    }
    for change in preview.files.iter().take(MAX_PREVIEW_FILES) {
        let symbol = match change.kind {
            oc_protocol::CheckpointFileChangeKind::Added => "+",
            oc_protocol::CheckpointFileChangeKind::Modified => "M",
            oc_protocol::CheckpointFileChangeKind::Deleted => "-",
        };
        lines.push(Line::from(Span::styled(
            truncate(
                &format!("  {symbol} {} ({})", change.path, change.bytes),
                max_width,
                ELLIPSIS,
            ),
            Style::default().fg(palette.fg),
        )));
    }
    if preview.files.len() > MAX_PREVIEW_FILES {
        lines.push(Line::from(Span::styled(
            format!("  … +{}", preview.files.len() - MAX_PREVIEW_FILES),
            Style::default().fg(palette.muted),
        )));
    }
    lines.push(Line::default());
    let options = [
        Text::CheckpointActionRestoreAll,
        Text::CheckpointActionConversationOnly,
        Text::CheckpointActionCancel,
    ];
    for (index, label) in options.iter().enumerate() {
        let marker = if index == selected {
            POINTER_ACTIVE
        } else {
            POINTER_NONE
        };
        lines.push(Line::from(Span::styled(
            format!("{marker}{}", text(state.locale, *label)),
            selected_style(palette, index == selected),
        )));
    }
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        text(state.locale, Text::CheckpointPreviewHint),
        Style::default().fg(palette.muted),
    )));
    render_popup(
        frame,
        area,
        text(state.locale, Text::CheckpointPreviewTitle),
        lines,
        palette,
    );
}
