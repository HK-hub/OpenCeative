//! 终端图片预览浮层：使用 `ratatui-image` 自适应终端图形协议。

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};
use ratatui_image::Image as TerminalImage;

use crate::app::image_preview::ImagePreviewState;
use crate::app::state::AppState;
use crate::i18n::{Text, text};
use crate::theme::Palette;
use crate::ui::modal::popup::popup;
use crate::ui::text::{ELLIPSIS, truncate};

/// 图片预览与终端边缘的留白。
const IMAGE_POPUP_MARGIN: u16 = 4;
/// 底部提示占用行数。
const HINT_ROWS: u16 = 1;

/// 绘制图片预览浮层。
pub(crate) fn draw_image_preview(
    frame: &mut Frame,
    state: &AppState,
    preview: &ImagePreviewState,
    palette: Palette,
) {
    let terminal = frame.area();
    let area = popup(
        terminal,
        terminal.width.saturating_sub(IMAGE_POPUP_MARGIN).max(10),
        terminal.height.saturating_sub(IMAGE_POPUP_MARGIN).max(5),
    );
    frame.render_widget(Clear, area);
    let title = format!(
        " {} {}/{} · {}x{} ",
        text(state.locale, Text::ImagePreviewTitle),
        preview.index + 1,
        preview.targets.len(),
        preview.width,
        preview.height
    );
    let title = truncate(&title, area.width.saturating_sub(4) as usize, ELLIPSIS);
    let block = Block::bordered()
        .border_style(Style::default().fg(palette.accent))
        .title(title);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let image_area = Rect::new(
        inner.x,
        inner.y,
        inner.width,
        inner.height.saturating_sub(HINT_ROWS),
    );
    if image_area.width > 0 && image_area.height > 0 {
        let size = preview.protocol.size();
        let width = size.width.min(image_area.width);
        let height = size.height.min(image_area.height);
        let target = Rect::new(
            image_area.x + image_area.width.saturating_sub(width) / 2,
            image_area.y + image_area.height.saturating_sub(height) / 2,
            width,
            height,
        );
        frame.render_widget(
            TerminalImage::new(&preview.protocol).allow_clipping(true),
            target,
        );
    }
    let hint_area = Rect::new(inner.x, inner.bottom().saturating_sub(1), inner.width, 1);
    let hint = Line::from(Span::styled(
        truncate(
            text(state.locale, Text::ImagePreviewHint),
            hint_area.width as usize,
            ELLIPSIS,
        ),
        Style::default().fg(palette.muted),
    ));
    frame.render_widget(Paragraph::new(hint), hint_area);
}
