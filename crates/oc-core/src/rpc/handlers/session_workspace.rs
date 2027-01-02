//! 会话工作目录与附加目录的阻塞校验封装。

use std::path::PathBuf;

use crate::harness::workspace_roots::{canonicalize_existing_dir, normalize_additional_dirs};

/// 在阻塞线程池中规范化单个会话主工作目录。
pub(super) async fn canonicalize_session_cwd(raw: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || canonicalize_existing_dir(&raw))
        .await
        .map_err(|error| format!("规范化工作目录任务失败：{error}"))?
        .map_err(|error| error.to_string())
}

/// 在阻塞线程池中规范化附加目录列表（相对主 cwd 校验、去重、去主 cwd）。
pub(super) async fn normalize_session_additional_dirs(
    cwd: &str,
    raw: Vec<String>,
) -> Result<Vec<String>, String> {
    let cwd = PathBuf::from(cwd);
    tokio::task::spawn_blocking(move || normalize_additional_dirs(&cwd, &raw))
        .await
        .map_err(|error| format!("规范化附加目录任务失败：{error}"))?
        .map_err(|error| error.to_string())
}
