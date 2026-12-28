//! 原生沙箱助手（`oc-sandbox-helper`）的路径解析。

use std::path::PathBuf;

use crate::harness::execution::types::ExecutionEnvironmentError;

/// 助手可执行文件名。
pub const HELPER_BINARY: &str = "oc-sandbox-helper";
const MISSING_HELPER: &str = "未找到沙箱助手 oc-sandbox-helper；请将其放在可执行文件同目录，或配置 execution.sandbox.helper_path";

/// 解析助手路径：优先配置，其次当前可执行文件同目录。
pub fn resolve(policy_helper: Option<&PathBuf>) -> Result<PathBuf, ExecutionEnvironmentError> {
    if let Some(path) = policy_helper {
        return Ok(path.clone());
    }
    let current = std::env::current_exe().map_err(|error| {
        ExecutionEnvironmentError::Unavailable(format!("{MISSING_HELPER}：{error}"))
    })?;
    let candidate = current
        .parent()
        .map(|dir| dir.join(HELPER_BINARY))
        .ok_or_else(|| ExecutionEnvironmentError::Unavailable(MISSING_HELPER.to_owned()))?;
    if candidate.is_file() {
        return Ok(candidate);
    }
    Err(ExecutionEnvironmentError::Unavailable(format!(
        "{MISSING_HELPER}（期望路径：{}）",
        candidate.display()
    )))
}
