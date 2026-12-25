//! 基于 ripgrep 遍历器的 glob 文件检索实现。

use crate::harness::execution::CancelToken;

use super::types::{GlobRequest, GlobResult, SearchError};
use super::walker::{build_overrides, metadata_error, walk_builder};

pub(super) fn glob_sync(
    request: GlobRequest,
    cancel: CancelToken,
) -> Result<GlobResult, SearchError> {
    let metadata =
        std::fs::metadata(&request.root).map_err(|error| metadata_error(error, &request.root))?;
    if !metadata.is_dir() {
        return Err(SearchError::NotFileOrDir(
            request.root.to_string_lossy().into_owned(),
        ));
    }
    let overrides = build_overrides(&request.root, &request.pattern)?;
    let limit = request.limit.max(1);
    let mut builder = walk_builder(&request.root, request.include_hidden);
    builder.overrides(overrides);
    let mut paths = Vec::new();
    let mut truncated = false;
    for entry in builder.build() {
        if *cancel.borrow() {
            return Err(SearchError::Cancelled);
        }
        let Ok(entry) = entry else {
            continue;
        };
        if !entry
            .file_type()
            .is_some_and(|file_type| file_type.is_file())
        {
            continue;
        }
        let Ok(relative) = entry.path().strip_prefix(&request.root) else {
            continue;
        };
        let display_path = relative.to_string_lossy().replace('\\', "/");
        if display_path.is_empty() {
            continue;
        }
        if paths.len() >= limit {
            truncated = true;
            break;
        }
        paths.push(display_path);
    }
    paths.sort();
    Ok(GlobResult { paths, truncated })
}
