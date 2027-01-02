//! 内联 scrollback 模式：把已稳定的转录前缀写入终端原生历史，
//! viewport 只保留未提交条目与流式输出。

use oc_client::{ToolCallStatus, TranscriptItem};
use ratatui::Terminal;
use ratatui::backend::Backend;
use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Widget};

use super::state::AppState;
use crate::ui::chat::transcript_item_lines;

/// 内联视口最大高度（行）。
pub const INLINE_MAX_VIEWPORT_ROWS: u16 = 24;
/// 单次 `insert_before` 写入的最大行数，避免超大单次操作。
const INLINE_FLUSH_CHUNK_ROWS: usize = 200;

/// 计算内联视口高度；不超过终端高度与配置上限。
pub fn viewport_height(screen_height: u16) -> u16 {
    screen_height.clamp(1, INLINE_MAX_VIEWPORT_ROWS)
}

/// 将稳定的转录前缀提交到终端 scrollback，并推进提交游标。
pub fn flush_inline_history<B: Backend>(
    terminal: &mut Terminal<B>,
    state: &mut AppState,
    width: u16,
) -> Result<(), B::Error> {
    if !state.inline_mode {
        return Ok(());
    }
    if state.clear_transcript {
        if let Some(active) = state.active.as_ref() {
            state.inline_committed_items = active.projection.transcript.len();
        }
        return Ok(());
    }
    let (flush_end, items) = {
        let Some(active) = state.active.as_ref() else {
            return Ok(());
        };
        let transcript = &active.projection.transcript;
        let start = state.inline_committed_items.min(transcript.len());
        let mut end = start;
        let mut items = Vec::new();
        for item in transcript.iter().skip(start) {
            if !is_stable(item) {
                break;
            }
            items.push(item.clone());
            end += 1;
        }
        (end, items)
    };
    if items.is_empty() {
        return Ok(());
    }
    let mut lines = Vec::new();
    for item in &items {
        lines.extend(transcript_item_lines(state, item, width as usize));
    }
    for chunk in lines.chunks(INLINE_FLUSH_CHUNK_ROWS) {
        let height = u16::try_from(chunk.len()).unwrap_or(u16::MAX);
        let lines: Vec<Line<'static>> = chunk.to_vec();
        terminal.insert_before(height, move |buffer| {
            Paragraph::new(lines).render(buffer.area, buffer);
        })?;
    }
    state.inline_committed_items = flush_end;
    Ok(())
}

fn is_stable(item: &TranscriptItem) -> bool {
    match item {
        TranscriptItem::User { .. }
        | TranscriptItem::Assistant { .. }
        | TranscriptItem::Notice { .. }
        | TranscriptItem::Error { .. } => true,
        TranscriptItem::Tool { status, .. } => *status != ToolCallStatus::Running,
    }
}
