//! Skill 元数据与文档：目录约定 `~/.opencreative/skills/<name>/SKILL.md`
//! 与 `<project>/.opencreative/skills/<name>/SKILL.md`。

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

const SCOPE_USER: &str = "user";
const SCOPE_PROJECT: &str = "project";
const SCOPE_BUILTIN: &str = "builtin";
const SKILL_ENTRY_FILE: &str = "SKILL.md";

/// Skill 作用域；项目级同名技能覆盖用户级。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillScope {
    /// Core 内置示例技能。
    Builtin,
    /// `~/.opencreative/skills`。
    User,
    /// `<project>/.opencreative/skills`。
    Project,
}

impl SkillScope {
    /// 稳定配置值。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Builtin => SCOPE_BUILTIN,
            Self::User => SCOPE_USER,
            Self::Project => SCOPE_PROJECT,
        }
    }
}

/// 技能目录下的附带资源（相对技能根目录）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SkillResources {
    /// `references/` 下的资料文件。
    pub references: Vec<String>,
    /// `scripts/` 下的脚本文件。
    pub scripts: Vec<String>,
}

/// Skill 的轻量元数据（渐进式披露第一层：只含名称与描述）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillMetadata {
    /// 技能名（frontmatter `name`，缺省取目录名）。
    pub name: String,
    /// 一句话描述（frontmatter `description`，必需）。
    pub description: String,
    /// 来源作用域。
    pub scope: SkillScope,
    /// 技能根目录（含 SKILL.md 与可能的脚本/参考资料）。
    pub dir: PathBuf,
    /// `SKILL.md` 绝对路径。
    pub entry_file: PathBuf,
    /// frontmatter `allowed-tools` 声明（空格分隔展开后的列表）。
    pub allowed_tools: Vec<String>,
    /// frontmatter 任意字符串元数据。
    pub metadata: BTreeMap<String, String>,
    /// frontmatter `license`。
    pub license: Option<String>,
    /// frontmatter `compatibility`。
    pub compatibility: Option<String>,
    /// 可选模型覆盖（Claude Code 兼容字段 `model` 或标准 `metadata.model`）。
    pub model: Option<String>,
    /// 是否禁止模型主动调用/发现该技能（Claude Code 兼容字段 `disable-model-invocation`）。
    pub disable_model_invocation: bool,
}

impl SkillMetadata {
    /// 入口文件名常量。
    pub fn entry_file_name() -> &'static str {
        SKILL_ENTRY_FILE
    }
}

/// 完整技能文档（渐进式披露第二层：按需加载正文）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillDocument {
    /// 元数据。
    pub metadata: SkillMetadata,
    /// frontmatter 之后的正文。
    pub body: String,
}
