//! 终端图片预览：从输入/历史附件收集图片，使用 `image` 限额解码与
//! `ratatui-image` 适配 Sixel/Kitty/iTerm2/Unicode halfblocks。

use std::io::Cursor;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use image::{DynamicImage, ImageDecoder, ImageReader, Limits};
use oc_client::TranscriptItem;
use oc_protocol::{MessageAttachment, MessageAttachmentKind};
use ratatui::layout::Size;
use ratatui_image::Resize;
use ratatui_image::picker::Picker;
use ratatui_image::protocol::Protocol;

use super::limits::{
    MAX_ATTACHMENT_BYTES, MAX_IMAGE_PREVIEW_ALLOC_BYTES, MAX_IMAGE_PREVIEW_DIMENSION,
    MAX_IMAGE_PREVIEW_TARGETS,
};
use super::modal::Overlay;
use super::state::AppState;

/// 一张可预览图片。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageTarget {
    /// 展示名称。
    pub name: String,
    /// MIME 类型。
    pub mime_type: String,
    /// base64 编码图片内容。
    pub data_base64: String,
}

/// 当前打开的图片预览。
pub struct ImagePreviewState {
    /// 可切换的图片列表。
    pub targets: Vec<ImageTarget>,
    /// 当前下标。
    pub index: usize,
    /// 当前图片的终端协议。
    pub protocol: Protocol,
    /// 原图像素宽。
    pub width: u32,
    /// 原图像素高。
    pub height: u32,
}

impl ImagePreviewState {
    /// 当前图片名称。
    pub fn current_name(&self) -> &str {
        self.targets
            .get(self.index)
            .map_or("", |target| target.name.as_str())
    }
}

/// 图片预览打开或切换错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImagePreviewError {
    /// 当前输入与历史中没有图片附件。
    #[error("当前没有可预览的图片")]
    NoImages,
    /// 指定序号越界。
    #[error("图片序号超出范围")]
    InvalidIndex,
    /// 当前格式不支持终端预览。
    #[error("暂不支持预览该图片格式：{0}")]
    UnsupportedFormat(String),
    /// 图片读取、解码或编码失败。
    #[error("无法预览图片：{0}")]
    Decode(String),
}

/// 按可选 1 起始序号打开图片预览；省略序号时打开最近一张。
pub fn open_preview(
    state: &mut AppState,
    requested: Option<usize>,
) -> Result<(), ImagePreviewError> {
    let size = crossterm::terminal::size().unwrap_or((80, 24));
    open_preview_with_size(state, requested, size)
}

/// 使用指定终端尺寸打开预览（测试注入尺寸）。
pub fn open_preview_with_size(
    state: &mut AppState,
    requested: Option<usize>,
    terminal_size: (u16, u16),
) -> Result<(), ImagePreviewError> {
    let targets = collect_targets(state);
    if targets.is_empty() {
        return Err(ImagePreviewError::NoImages);
    }
    let index = match requested {
        Some(index) if index >= 1 && index <= targets.len() => index - 1,
        Some(_) => return Err(ImagePreviewError::InvalidIndex),
        None => targets.len() - 1,
    };
    let (protocol, width, height) = build_protocol(&state.picker, &targets[index], terminal_size)?;
    state.image_preview = Some(ImagePreviewState {
        targets,
        index,
        protocol,
        width,
        height,
    });
    state.overlay = Some(Overlay::ImagePreview);
    Ok(())
}

/// 在当前预览内左右切换图片（循环）；解码失败时保持原图。
pub fn navigate_preview(state: &mut AppState, delta: isize) -> Result<(), ImagePreviewError> {
    let Some(preview) = state.image_preview.as_ref() else {
        return Ok(());
    };
    let count = preview.targets.len();
    if count <= 1 {
        return Ok(());
    }
    let next = (preview.index as isize + delta).rem_euclid(count as isize) as usize;
    let size = crossterm::terminal::size().unwrap_or((80, 24));
    let (protocol, width, height) = build_protocol(&state.picker, &preview.targets[next], size)?;
    let Some(preview) = state.image_preview.as_mut() else {
        return Ok(());
    };
    preview.index = next;
    preview.protocol = protocol;
    preview.width = width;
    preview.height = height;
    Ok(())
}

/// 关闭预览并释放当前协议状态。
pub fn close_preview(state: &mut AppState) {
    state.overlay = None;
    state.image_preview = None;
}

fn collect_targets(state: &AppState) -> Vec<ImageTarget> {
    let mut targets = Vec::new();
    if let Some(active) = state.active.as_ref() {
        for item in &active.projection.transcript {
            if let TranscriptItem::User { attachments, .. } = item {
                for attachment in attachments {
                    push_target(&mut targets, attachment);
                }
            }
        }
    }
    for attachment in &state.composer.attachments {
        push_target(&mut targets, attachment);
    }
    if targets.len() > MAX_IMAGE_PREVIEW_TARGETS {
        let drop_count = targets.len() - MAX_IMAGE_PREVIEW_TARGETS;
        targets.drain(..drop_count);
    }
    targets
}

fn push_target(targets: &mut Vec<ImageTarget>, attachment: &MessageAttachment) {
    if attachment.kind != MessageAttachmentKind::Image {
        return;
    }
    let Some(data_base64) = attachment.data_base64.as_ref() else {
        return;
    };
    let name = attachment
        .name
        .clone()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| attachment.mime_type.clone());
    targets.push(ImageTarget {
        name,
        mime_type: attachment.mime_type.clone(),
        data_base64: data_base64.clone(),
    });
}

fn build_protocol(
    picker: &Picker,
    target: &ImageTarget,
    terminal_size: (u16, u16),
) -> Result<(Protocol, u32, u32), ImagePreviewError> {
    if target.mime_type.eq_ignore_ascii_case("image/svg+xml") {
        return Err(ImagePreviewError::UnsupportedFormat(
            "image/svg+xml".to_owned(),
        ));
    }
    let bytes = STANDARD
        .decode(&target.data_base64)
        .map_err(|error| ImagePreviewError::Decode(format!("base64 解码失败：{error}")))?;
    if bytes.len() as u64 > MAX_ATTACHMENT_BYTES {
        return Err(ImagePreviewError::Decode(format!(
            "图片超过 {MAX_ATTACHMENT_BYTES} 字节上限"
        )));
    }
    let image = decode_image(&bytes)?;
    let width = image.width();
    let height = image.height();
    let columns = terminal_size.0.saturating_sub(8).max(8);
    let rows = terminal_size.1.saturating_sub(8).max(5);
    let protocol = picker
        .new_protocol(image, Size::new(columns, rows), Resize::Fit(None))
        .map_err(|error| ImagePreviewError::Decode(error.to_string()))?;
    Ok((protocol, width, height))
}

fn decode_image(bytes: &[u8]) -> Result<DynamicImage, ImagePreviewError> {
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_IMAGE_PREVIEW_ALLOC_BYTES);
    limits.max_image_width = Some(MAX_IMAGE_PREVIEW_DIMENSION);
    limits.max_image_height = Some(MAX_IMAGE_PREVIEW_DIMENSION);
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| ImagePreviewError::Decode(format!("识别图片格式失败：{error}")))?;
    let mut reader = reader;
    reader.limits(limits.clone());
    let mut decoder = reader
        .into_decoder()
        .map_err(|error| ImagePreviewError::Decode(format!("创建图片解码器失败：{error}")))?;
    limits
        .reserve(decoder.total_bytes())
        .map_err(|error| ImagePreviewError::Decode(format!("图片内存超限：{error}")))?;
    decoder
        .set_limits(limits)
        .map_err(|error| ImagePreviewError::Decode(error.to_string()))?;
    let orientation = decoder.orientation().ok();
    let mut image = DynamicImage::from_decoder(decoder)
        .map_err(|error| ImagePreviewError::Decode(format!("图片解码失败：{error}")))?;
    if let Some(orientation) = orientation {
        image.apply_orientation(orientation);
    }
    Ok(image)
}
