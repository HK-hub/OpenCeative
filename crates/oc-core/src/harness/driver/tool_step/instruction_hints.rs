//! 从工具路径参数提取子目录指令候选目录（同步、只读，供阻塞线程池调用）。

use std::path::{Path, PathBuf};

/// 工具参数中可触发子目录指令加载的路径字段。
const PATH_ARG_KEYS: [&str; 3] = ["path", "from", "to"];
/// 路径参数长度上限（防止异常参数拖慢解析）。
const MAX_PATH_ARG_CHARS: usize = 4096;

/// 解析工具参数中的路径字段，返回工作区内由近及远的已有目录链。
pub(super) fn collect_instruction_dirs(cwd: &Path, arguments: &str) -> Vec<PathBuf> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(arguments) else {
        return Vec::new();
    };
    let Some(object) = value.as_object() else {
        return Vec::new();
    };
    let Ok(workspace) = std::fs::canonicalize(cwd) else {
        return Vec::new();
    };
    let mut dirs = Vec::new();
    for key in PATH_ARG_KEYS {
        let Some(raw) = object.get(key).and_then(serde_json::Value::as_str) else {
            continue;
        };
        let raw = raw.trim();
        if raw.is_empty() || raw.chars().count() > MAX_PATH_ARG_CHARS {
            continue;
        }
        let candidate = {
            let path = Path::new(raw);
            if path.is_absolute() {
                path.to_path_buf()
            } else {
                cwd.join(path)
            }
        };
        let directory = if candidate.is_dir() {
            candidate
        } else {
            match candidate.parent() {
                Some(parent) => parent.to_path_buf(),
                None => continue,
            }
        };
        let Some(mut canonical) = nearest_existing_dir_within(&workspace, &directory) else {
            continue;
        };
        while canonical != workspace {
            dirs.push(canonical.clone());
            let Some(parent) = canonical.parent() else {
                break;
            };
            if !parent.starts_with(&workspace) {
                break;
            }
            canonical = parent.to_path_buf();
        }
    }
    dirs
}

fn nearest_existing_dir_within(workspace: &Path, directory: &Path) -> Option<PathBuf> {
    let mut current = directory.to_path_buf();
    loop {
        if let Ok(canonical) = std::fs::canonicalize(&current) {
            return (canonical.starts_with(workspace) && canonical.is_dir()).then_some(canonical);
        }
        let parent = current.parent()?;
        if parent == current {
            return None;
        }
        current = parent.to_path_buf();
    }
}
