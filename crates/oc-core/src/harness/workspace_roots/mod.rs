//! 多根工作区目录规范化：把会话附加目录转换为去重、规范化的绝对路径。
//!
//! 该组件只负责写入前的纯校验与规范化；运行时路径解析仍由工具层
//! `resolve_workspace_path` 统一执行，
//! 防止把“已授权路径”与“路径安全边界”混成两套规则。

mod error;
mod normalize;

pub use error::WorkspaceDirError;
pub(crate) use normalize::comparable_path;
pub use normalize::{MAX_ADDITIONAL_DIRS, canonicalize_existing_dir, normalize_additional_dirs};
