//! 搜索错误到工具错误的统一映射。

use crate::harness::search::SearchError;

use super::super::contract::ToolError;

pub(crate) fn map_search_error(error: SearchError, raw_path: &str) -> ToolError {
    match error {
        SearchError::InvalidPattern(message)
        | SearchError::InvalidGlob(message)
        | SearchError::InvalidFileType(message) => ToolError::InvalidArguments(message),
        SearchError::NotFound(_) | SearchError::NotFileOrDir(_) => {
            ToolError::NotAFile(raw_path.to_owned())
        }
        SearchError::Cancelled => ToolError::Cancelled,
        SearchError::Io(message) => ToolError::Io(message),
    }
}
