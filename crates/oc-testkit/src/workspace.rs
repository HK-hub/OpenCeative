//! 测试临时工作区：唯一目录并在 `Drop` 时清理。

use std::path::{Path, PathBuf};

/// 测试独占临时目录；离开作用域时递归删除。
#[derive(Debug)]
pub struct TestDir {
    path: PathBuf,
}

impl TestDir {
    /// 在系统临时目录下创建带随机后缀的测试目录。
    ///
    /// # Errors
    /// 目录创建失败时返回 IO 错误。
    pub fn new(prefix: &str) -> std::io::Result<Self> {
        let sanitized: String = prefix
            .chars()
            .map(|character| {
                if character.is_ascii_alphanumeric() || character == '_' || character == '-' {
                    character
                } else {
                    '-'
                }
            })
            .collect();
        let path =
            std::env::temp_dir().join(format!("oc-testkit-{sanitized}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&path)?;
        Ok(Self { path })
    }

    /// 返回目录绝对路径。
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 在目录内写入文本文件，必要时创建父目录。
    ///
    /// # Errors
    /// 目录或文件写入失败时返回 IO 错误。
    pub fn write(&self, relative: &str, content: &str) -> std::io::Result<()> {
        let target = self.path.join(relative);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(target, content)
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}
