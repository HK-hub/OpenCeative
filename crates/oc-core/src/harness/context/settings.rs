//! 项目指令加载配置：目录检索、单文件/总量预算与缓存容量。

use serde::{Deserialize, Serialize};

/// 向上检索的最大目录层数默认值。
pub const DEFAULT_INSTRUCTION_MAX_DIRS: usize = 8;
/// 向上检索的最大目录层数下界。
pub const MIN_INSTRUCTION_MAX_DIRS: usize = 1;
/// 向上检索的最大目录层数上界。
pub const MAX_INSTRUCTION_MAX_DIRS: usize = 64;
/// 单文件字节预算默认值。
pub const DEFAULT_INSTRUCTION_MAX_FILE_BYTES: usize = 64 * 1024;
/// 单文件字节预算下界。
pub const MIN_INSTRUCTION_MAX_FILE_BYTES: usize = 1_024;
/// 单文件字节预算上界。
pub const MAX_INSTRUCTION_MAX_FILE_BYTES: usize = 1024 * 1024;
/// 总字节预算默认值。
pub const DEFAULT_INSTRUCTION_MAX_TOTAL_BYTES: usize = 128 * 1024;
/// 总字节预算下界。
pub const MIN_INSTRUCTION_MAX_TOTAL_BYTES: usize = 1_024;
/// 总字节预算上界。
pub const MAX_INSTRUCTION_MAX_TOTAL_BYTES: usize = 4 * 1024 * 1024;
/// 缓存工作区数量默认值。
pub const DEFAULT_INSTRUCTION_MAX_CACHED_WORKSPACES: usize = 16;
/// 缓存工作区数量上界。
pub const MAX_INSTRUCTION_MAX_CACHED_WORKSPACES: usize = 256;
/// 单 turn 追踪子目录数量默认值。
pub const DEFAULT_INSTRUCTION_MAX_TRACKED_DIRS: usize = 16;
/// 单 turn 追踪子目录数量上界。
pub const MAX_INSTRUCTION_MAX_TRACKED_DIRS: usize = 64;

/// 项目/用户指令加载设置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct InstructionSettings {
    /// 向上检索目录层数。
    pub max_dirs: usize,
    /// 单个指令文件最大字节数。
    pub max_file_bytes: usize,
    /// 本次加载总字节预算。
    pub max_total_bytes: usize,
    /// 加载器缓存的工作区数量。
    pub max_cached_workspaces: usize,
    /// 单 turn 最多追踪的按需子目录数量。
    pub max_tracked_dirs: usize,
}

impl Default for InstructionSettings {
    fn default() -> Self {
        Self {
            max_dirs: DEFAULT_INSTRUCTION_MAX_DIRS,
            max_file_bytes: DEFAULT_INSTRUCTION_MAX_FILE_BYTES,
            max_total_bytes: DEFAULT_INSTRUCTION_MAX_TOTAL_BYTES,
            max_cached_workspaces: DEFAULT_INSTRUCTION_MAX_CACHED_WORKSPACES,
            max_tracked_dirs: DEFAULT_INSTRUCTION_MAX_TRACKED_DIRS,
        }
    }
}

impl InstructionSettings {
    /// 校验各范围约束；非法配置在启动/热重载时拒绝。
    pub fn validate(&self) -> Result<(), String> {
        if !(MIN_INSTRUCTION_MAX_DIRS..=MAX_INSTRUCTION_MAX_DIRS).contains(&self.max_dirs) {
            return Err(format!(
                "instructions.max_dirs 必须在 {MIN_INSTRUCTION_MAX_DIRS}..={MAX_INSTRUCTION_MAX_DIRS} 范围内"
            ));
        }
        if !(MIN_INSTRUCTION_MAX_FILE_BYTES..=MAX_INSTRUCTION_MAX_FILE_BYTES)
            .contains(&self.max_file_bytes)
        {
            return Err(format!(
                "instructions.max_file_bytes 必须在 {MIN_INSTRUCTION_MAX_FILE_BYTES}..={MAX_INSTRUCTION_MAX_FILE_BYTES} 范围内"
            ));
        }
        if !(MIN_INSTRUCTION_MAX_TOTAL_BYTES..=MAX_INSTRUCTION_MAX_TOTAL_BYTES)
            .contains(&self.max_total_bytes)
        {
            return Err(format!(
                "instructions.max_total_bytes 必须在 {MIN_INSTRUCTION_MAX_TOTAL_BYTES}..={MAX_INSTRUCTION_MAX_TOTAL_BYTES} 范围内"
            ));
        }
        if self.max_cached_workspaces == 0
            || self.max_cached_workspaces > MAX_INSTRUCTION_MAX_CACHED_WORKSPACES
        {
            return Err(format!(
                "instructions.max_cached_workspaces 必须在 1..={MAX_INSTRUCTION_MAX_CACHED_WORKSPACES} 范围内"
            ));
        }
        if self.max_tracked_dirs == 0 || self.max_tracked_dirs > MAX_INSTRUCTION_MAX_TRACKED_DIRS {
            return Err(format!(
                "instructions.max_tracked_dirs 必须在 1..={MAX_INSTRUCTION_MAX_TRACKED_DIRS} 范围内"
            ));
        }
        Ok(())
    }
}
