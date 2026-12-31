//! 媒体文件扩展名识别：文本读取工具与提示词 `@file` 解析共用。

use std::path::Path;

use oc_protocol::MessageAttachmentKind;

/// 可内联为多模态附件的媒体类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MediaKind {
    /// MIME 类型。
    pub(crate) mime_type: &'static str,
    /// 附件类型。
    pub(crate) attachment_kind: MessageAttachmentKind,
    /// 中文展示标签。
    pub(crate) label: &'static str,
}

/// 按扩展名识别图片/PDF；其他文件返回 `None`。
pub(crate) fn detect_media_kind(path: &Path) -> Option<MediaKind> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    match extension.as_str() {
        "png" => Some(MediaKind {
            mime_type: "image/png",
            attachment_kind: MessageAttachmentKind::Image,
            label: "图片",
        }),
        "jpg" | "jpeg" => Some(MediaKind {
            mime_type: "image/jpeg",
            attachment_kind: MessageAttachmentKind::Image,
            label: "图片",
        }),
        "gif" => Some(MediaKind {
            mime_type: "image/gif",
            attachment_kind: MessageAttachmentKind::Image,
            label: "图片",
        }),
        "webp" => Some(MediaKind {
            mime_type: "image/webp",
            attachment_kind: MessageAttachmentKind::Image,
            label: "图片",
        }),
        "pdf" => Some(MediaKind {
            mime_type: "application/pdf",
            attachment_kind: MessageAttachmentKind::File,
            label: "PDF",
        }),
        _ => None,
    }
}
