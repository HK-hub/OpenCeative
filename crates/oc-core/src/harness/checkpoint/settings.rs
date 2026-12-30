//! 会话检查点配置：默认值、边界与组合校验。

use serde::{Deserialize, Serialize};

use crate::config_system::{
    KEY_CHECKPOINT_MAX_FILE_BYTES, KEY_CHECKPOINT_MAX_FILES, KEY_CHECKPOINT_MAX_TOTAL_BYTES,
    KEY_CHECKPOINT_OPERATION_TIMEOUT_MS, KEY_CHECKPOINT_RETENTION_COUNT,
};

/// 默认快照最大文件数。
pub const DEFAULT_CHECKPOINT_MAX_FILES: usize = 20_000;
/// 默认快照单文件最大字节数。
pub const DEFAULT_CHECKPOINT_MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
/// 默认快照总字节上限。
pub const DEFAULT_CHECKPOINT_MAX_TOTAL_BYTES: u64 = 64 * 1024 * 1024;
/// 默认单会话检查点保留数。
pub const DEFAULT_CHECKPOINT_RETENTION_COUNT: usize = 100;
/// 默认检查点操作超时（毫秒）。
pub const DEFAULT_CHECKPOINT_OPERATION_TIMEOUT_MS: u64 = 30_000;
/// 默认排除 glob。
pub const DEFAULT_CHECKPOINT_EXCLUDE_GLOBS: [&str; 4] = [
    ".git/**",
    ".opencreative/**",
    "**/node_modules/**",
    "**/target/**",
];
/// `max_files` 下限。
pub const MIN_CHECKPOINT_MAX_FILES: usize = 1;
/// `max_files` 上限。
pub const MAX_CHECKPOINT_MAX_FILES: usize = 200_000;
/// `max_file_bytes` 下限。
pub const MIN_CHECKPOINT_MAX_FILE_BYTES: u64 = 1024;
/// `max_file_bytes` 上限。
pub const MAX_CHECKPOINT_MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
/// `max_total_bytes` 下限。
pub const MIN_CHECKPOINT_MAX_TOTAL_BYTES: u64 = 1024 * 1024;
/// `max_total_bytes` 上限。
pub const MAX_CHECKPOINT_MAX_TOTAL_BYTES: u64 = 1024 * 1024 * 1024;
/// `retention_count` 下限。
pub const MIN_CHECKPOINT_RETENTION_COUNT: usize = 1;
/// `retention_count` 上限。
pub const MAX_CHECKPOINT_RETENTION_COUNT: usize = 1_000;
/// 操作超时下限（毫秒）。
pub const MIN_CHECKPOINT_OPERATION_TIMEOUT_MS: u64 = 1_000;
/// 操作超时上限（毫秒）。
pub const MAX_CHECKPOINT_OPERATION_TIMEOUT_MS: u64 = 300_000;

/// 检查点配置错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CheckpointSettingsError {
    /// 数值超出允许范围。
    #[error("{key} 必须在 {min}..={max} 范围内")]
    OutOfRange {
        /// 配置键名。
        key: &'static str,
        /// 下限。
        min: u64,
        /// 上限。
        max: u64,
    },
    /// 排除 glob 非法。
    #[error("checkpoint.exclude_globs 包含非法模式：{0}")]
    InvalidGlob(String),
    /// 总量小于单文件上限。
    #[error("checkpoint.max_total_bytes 不能小于 checkpoint.max_file_bytes")]
    TotalSmallerThanFile,
}

/// 会话检查点运行配置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointSettings {
    /// 是否启用检查点。
    pub enabled: bool,
    /// 是否在 turn 开始前自动捕获。
    pub capture_on_turn_start: bool,
    /// 是否包含被忽略文件。
    pub include_ignored_files: bool,
    /// 相对工作区排除 glob。
    pub exclude_globs: Vec<String>,
    /// 最大文件数。
    pub max_files: usize,
    /// 单文件最大字节。
    pub max_file_bytes: u64,
    /// 总字节上限。
    pub max_total_bytes: u64,
    /// 单会话保留数量。
    pub retention_count: usize,
    /// 操作超时毫秒。
    pub operation_timeout_ms: u64,
}

impl Default for CheckpointSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            capture_on_turn_start: true,
            include_ignored_files: false,
            exclude_globs: DEFAULT_CHECKPOINT_EXCLUDE_GLOBS
                .iter()
                .map(|glob| (*glob).to_owned())
                .collect(),
            max_files: DEFAULT_CHECKPOINT_MAX_FILES,
            max_file_bytes: DEFAULT_CHECKPOINT_MAX_FILE_BYTES,
            max_total_bytes: DEFAULT_CHECKPOINT_MAX_TOTAL_BYTES,
            retention_count: DEFAULT_CHECKPOINT_RETENTION_COUNT,
            operation_timeout_ms: DEFAULT_CHECKPOINT_OPERATION_TIMEOUT_MS,
        }
    }
}

impl CheckpointSettings {
    /// 校验范围与组合约束。
    pub fn validate(&self) -> Result<(), CheckpointSettingsError> {
        check_range(
            KEY_CHECKPOINT_MAX_FILES,
            self.max_files as u64,
            MIN_CHECKPOINT_MAX_FILES as u64,
            MAX_CHECKPOINT_MAX_FILES as u64,
        )?;
        check_range(
            KEY_CHECKPOINT_MAX_FILE_BYTES,
            self.max_file_bytes,
            MIN_CHECKPOINT_MAX_FILE_BYTES,
            MAX_CHECKPOINT_MAX_FILE_BYTES,
        )?;
        check_range(
            KEY_CHECKPOINT_MAX_TOTAL_BYTES,
            self.max_total_bytes,
            MIN_CHECKPOINT_MAX_TOTAL_BYTES,
            MAX_CHECKPOINT_MAX_TOTAL_BYTES,
        )?;
        check_range(
            KEY_CHECKPOINT_RETENTION_COUNT,
            self.retention_count as u64,
            MIN_CHECKPOINT_RETENTION_COUNT as u64,
            MAX_CHECKPOINT_RETENTION_COUNT as u64,
        )?;
        check_range(
            KEY_CHECKPOINT_OPERATION_TIMEOUT_MS,
            self.operation_timeout_ms,
            MIN_CHECKPOINT_OPERATION_TIMEOUT_MS,
            MAX_CHECKPOINT_OPERATION_TIMEOUT_MS,
        )?;
        if self.max_total_bytes < self.max_file_bytes {
            return Err(CheckpointSettingsError::TotalSmallerThanFile);
        }
        for pattern in &self.exclude_globs {
            let trimmed = pattern.trim();
            if trimmed.is_empty()
                || trimmed != pattern
                || trimmed.chars().any(char::is_control)
                || globset::Glob::new(trimmed).is_err()
            {
                return Err(CheckpointSettingsError::InvalidGlob(pattern.clone()));
            }
        }
        Ok(())
    }
}

fn check_range(
    key: &'static str,
    value: u64,
    min: u64,
    max: u64,
) -> Result<(), CheckpointSettingsError> {
    if !(min..=max).contains(&value) {
        return Err(CheckpointSettingsError::OutOfRange { key, min, max });
    }
    Ok(())
}
