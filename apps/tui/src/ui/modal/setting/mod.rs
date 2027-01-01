//! 设置类浮层：主题选择器、权限规则、设置页、单行输入与文本输出。
//!
//! 每个浮层一个文件，几何与样式原语来自 `super::popup`。

mod form;
mod rules;
mod settings;
mod text_output;
mod theme;

pub(crate) use form::draw_prompt;
pub(crate) use rules::draw_rules;
pub(crate) use settings::draw_settings;
pub(crate) use text_output::draw_text_output;
pub(crate) use theme::draw_theme_picker;
