//! 待办清单配置：条目数量与字段长度上限。

use serde::{Deserialize, Serialize};

/// 待办条数默认上限。
pub const DEFAULT_TODO_MAX_ITEMS: usize = 100;
/// 待办条数配置上限。
pub const MAX_TODO_MAX_ITEMS: usize = 1_000;
/// 单条内容默认字符上限。
pub const DEFAULT_TODO_MAX_CONTENT_CHARS: usize = 500;
/// 单条内容配置上限。
pub const MAX_TODO_MAX_CONTENT_CHARS: usize = 10_000;
/// 进行时描述默认字符上限。
pub const DEFAULT_TODO_MAX_ACTIVE_FORM_CHARS: usize = 200;
/// 进行时描述配置上限（与既有工具 schema 保持一致）。
pub const MAX_TODO_MAX_ACTIVE_FORM_CHARS: usize = 200;

/// 会话待办清单限制设置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TodoSettings {
    /// 单个会话最多保存的待办条数。
    pub max_items: usize,
    /// 单条待办内容最大字符数。
    pub max_content_chars: usize,
    /// 单条进行时描述最大字符数。
    pub max_active_form_chars: usize,
}

impl Default for TodoSettings {
    fn default() -> Self {
        Self {
            max_items: DEFAULT_TODO_MAX_ITEMS,
            max_content_chars: DEFAULT_TODO_MAX_CONTENT_CHARS,
            max_active_form_chars: DEFAULT_TODO_MAX_ACTIVE_FORM_CHARS,
        }
    }
}

impl TodoSettings {
    /// 校验范围约束；非法配置在启动/热重载时拒绝。
    pub fn validate(&self) -> Result<(), String> {
        if self.max_items == 0 || self.max_items > MAX_TODO_MAX_ITEMS {
            return Err(format!(
                "todo.max_items 必须在 1..={MAX_TODO_MAX_ITEMS} 范围内"
            ));
        }
        if self.max_content_chars == 0 || self.max_content_chars > MAX_TODO_MAX_CONTENT_CHARS {
            return Err(format!(
                "todo.max_content_chars 必须在 1..={MAX_TODO_MAX_CONTENT_CHARS} 范围内"
            ));
        }
        if self.max_active_form_chars == 0
            || self.max_active_form_chars > MAX_TODO_MAX_ACTIVE_FORM_CHARS
        {
            return Err(format!(
                "todo.max_active_form_chars 必须在 1..={MAX_TODO_MAX_ACTIVE_FORM_CHARS} 范围内"
            ));
        }
        Ok(())
    }
}
