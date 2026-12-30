//! Skill 技能体系：`~/.opencreative/skills/<name>/SKILL.md` 目录约定 +
//! 渐进式披露（第一层索引常驻、第二层正文按需 `load_skill`）。
//!
//! Skill 只是声明式指令与附带资料，不执行宿主代码。

mod builtin;
mod catalog;
mod error;
mod fragment;
mod render;
mod settings;
mod types;

pub use catalog::{FileSkillCatalog, SkillCatalog, SkillRoot, home_dir};
pub use error::SkillError;
pub use fragment::SkillIndexFragment;
pub use render::{
    SKILL_INDEX_HEADER, SkillIndexSelection, render_skill_index, within_token_budget,
};
pub use settings::{
    DEFAULT_SKILL_MAX_TOKENS, DEFAULT_SKILL_SEARCH_ENABLED, DEFAULT_SKILL_SEARCH_LIMIT,
    MAX_SKILL_SEARCH_LIMIT, SkillSettings,
};
pub use types::{SkillDocument, SkillMetadata, SkillResources, SkillScope};
