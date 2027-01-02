//! 中文（zh-CN）翻译表：按领域拆分，覆盖全部 `Text` 键。
//!
//! 新增键必须在 `text_table.rs` 定义，并由 `tests/i18n.rs` 的 `Text::ALL` 覆盖测试
//! 保证两种语言都返回非空文案。

mod features;
mod shell;

use super::Text;

pub(super) fn translate(key: Text) -> &'static str {
    shell::translate(key)
        .or_else(|| features::translate(key))
        .unwrap_or("")
}
