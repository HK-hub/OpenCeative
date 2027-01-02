//! TUI 本地附件与图像预览的共享资源上限。

/// 单附件读取上限（8 MiB），避免经 IPC 传输过大文件。
pub(crate) const MAX_ATTACHMENT_BYTES: u64 = 8 * 1024 * 1024;
/// 图片解码最大堆分配（32 MiB）。
pub(crate) const MAX_IMAGE_PREVIEW_ALLOC_BYTES: u64 = 32 * 1024 * 1024;
/// 图片解码允许的最大单边像素数。
pub(crate) const MAX_IMAGE_PREVIEW_DIMENSION: u32 = 8_192;
/// 图片预览目标上限，避免长期持有过多 base64 副本。
pub(crate) const MAX_IMAGE_PREVIEW_TARGETS: usize = 16;
