//! 系统提示词体系：内置多角色模板（code/design/work/general）+ 变量渲染 +
//! 用户身份提示词注入。
//!
//! 组合顺序固定为「模板正文 → 身份区块」，模板正文是稳定前缀，利于 Prompt Cache。

mod builtin;
mod registry;
mod render;
mod template;

pub use builtin::{BuiltinPrompt, builtin_templates};
pub use registry::{DEFAULT_PROMPT_TEMPLATE, PromptRegistry, builtin_registry};
pub use render::{IDENTITY_HEADER, compose, render_template};
pub use template::{PromptCategory, PromptTemplate, PromptVariables, format_utc_date};
