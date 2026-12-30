//! 系统提示词体系：五模式身份（code/work/design/team/general）、分节装配模板、
//! 风格模板与用户身份注入。
//!
//! [`PromptAssembler`] 按 `prompt.assembly.*` 模板顺序装配 identity/style/tools/
//! skills/workspace/platform/project_instructions/user_identity 各 section；静态与
//! 会话级 section 按内容指纹缓存，变化时按需重算，保持稳定前缀利于 Prompt Cache。

mod assembly;
mod builtin;
mod identity;
mod registry;
mod render;
mod template;

pub use assembly::{
    PromptAssembler, PromptAssemblyInput, PromptAssemblyOutput, PromptSectionTrace, SECTION_NAMES,
    TemplatePromptAssembler, apply_environment, is_known_section, plain_assembly_input,
};
pub use builtin::{BuiltinPrompt, builtin_templates};
pub use identity::{
    MAX_ASSEMBLY_TEMPLATE_CHARS, MAX_IDENTITY_PROMPT_CHARS, PromptIdentityType, PromptSettings,
    PromptSettingsError, identity_type_for_style,
};
pub use registry::{DEFAULT_PROMPT_TEMPLATE, PromptRegistry, builtin_registry};
pub use render::{IDENTITY_HEADER, compose, render_template};
pub use template::{PromptCategory, PromptTemplate, PromptVariables, format_utc_date};
