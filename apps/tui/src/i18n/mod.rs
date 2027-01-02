//! TUI 文案层（zh-CN 默认 / en-US）。
//!
//! 装配关系：
//! - [`Locale`] 语言区域与解析；
//! - [`Text`] 全部界面文案键（见 `text_table.rs`，单一定义源）；
//! - `zh_cn/` / `en_us/` 两张按领域拆分的翻译表，由 `Text::ALL` 覆盖测试保证不漏翻；
//! - [`LocalizedText`] 带参数的提示文本，渲染时才决定语言，
//!   因此异步副作用层无需持有当前 locale，也不会在切换语言后留下旧文案。
//!
//! 关键不变量：任何用户可见文案必须来自本模块；禁止在 UI 或应用层硬编码文案。

mod en_us;
mod locale;
mod localized;
mod text_keys;
mod text_table;
mod zh_cn;

pub use locale::Locale;
pub use localized::{Arg, LocalizedText};
pub use text_table::Text;

/// 返回无参数文案。
#[must_use]
pub fn text(locale: Locale, key: Text) -> &'static str {
    key.translate(locale)
}

/// 返回按位置填充参数后的文案。
#[must_use]
pub fn text_with(locale: Locale, key: Text, args: &[Arg]) -> String {
    LocalizedText::with_args(key, args.to_vec()).render(locale)
}
