//! 系统提示词分节装配：模板决定 section 顺序，按内容指纹缓存重算。
//!
//! 装配采用单遍模板扫描：section 内容不会被再次当作模板展开；未出现在模板中
//! 的 section 不会进入最终提示词。每个 section 以 `(session_id, section)` 为键
//! 按内容指纹缓存，只有输入变化（工具、Skill、工作区、身份等）时才重新渲染。

mod assembler;
mod sections;
mod types;

pub use assembler::TemplatePromptAssembler;
pub use sections::{SECTION_NAMES, is_known_section};
pub use types::{
    PromptAssembler, PromptAssemblyInput, PromptAssemblyOutput, PromptSectionTrace,
    apply_environment, plain_assembly_input,
};
