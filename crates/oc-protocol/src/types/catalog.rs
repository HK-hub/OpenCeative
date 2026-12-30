//! Prompt 模板与 Memory 管理协议 DTO。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Prompt 模板目录条目。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PromptTemplateDescriptor {
    /// 模板稳定标识。
    pub id: String,
    /// 展示名称。
    pub name: String,
    /// 用途说明。
    pub description: String,
    /// 分类（code/design/work/general）。
    pub category: String,
}

/// `prompt.list` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PromptListResult {
    /// 按标识排序的模板列表。
    pub templates: Vec<PromptTemplateDescriptor>,
}

/// `prompt.preview` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PromptPreviewParams {
    /// 模板标识。
    pub template_id: String,
    /// 渲染用工作区路径。
    pub workspace: String,
    /// 用户身份/偏好提示词。
    #[serde(default)]
    pub identity: Option<String>,
    /// 可选模式（code/work/design/team/general）；省略时按模板推断。
    #[serde(default)]
    pub mode: Option<String>,
}

/// `prompt.preview` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PromptPreviewResult {
    /// 渲染后的完整系统提示词。
    pub rendered: String,
}

/// 记忆条目 DTO。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryEntryDto {
    /// 记忆标识。
    pub id: String,
    /// 作用域（user/project/session）。
    pub scope: String,
    /// 作用域标识。
    pub scope_id: String,
    /// 记忆类型。
    pub kind: String,
    /// 记忆正文。
    pub content: String,
    /// 重要性（1..=5）。
    pub importance: u8,
    /// 是否固定召回。
    pub pinned: bool,
    /// 可信度。
    pub trust: String,
    /// 召回次数。
    pub use_count: u32,
    /// 最近更新时间，UTC Unix 毫秒。
    pub updated_at_ms: u64,
}

/// `memory.list` 请求参数。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryListParams {
    /// 可选作用域过滤。
    #[serde(default)]
    pub scope: Option<String>,
    /// 可选作用域标识过滤。
    #[serde(default)]
    pub scope_id: Option<String>,
    /// 可选类型过滤。
    #[serde(default)]
    pub kind: Option<String>,
    /// 可选返回条数上限。
    #[serde(default)]
    pub limit: Option<u32>,
}

/// `memory.list` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryListResult {
    /// 记忆条目列表。
    pub entries: Vec<MemoryEntryDto>,
}

/// `memory.delete` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryDeleteParams {
    /// 记忆标识。
    pub id: String,
}

/// `memory.delete` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryDeleteResult {
    /// 是否实际删除。
    pub deleted: bool,
}

/// Skill 目录条目。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SkillDescriptor {
    /// 技能名。
    pub name: String,
    /// 一句话描述。
    pub description: String,
    /// 来源作用域（builtin/user/project）。
    pub scope: String,
    /// `allowed-tools` 白名单。
    pub allowed_tools: Vec<String>,
    /// frontmatter 自定义元数据。
    pub metadata: BTreeMap<String, String>,
    /// 许可证声明。
    pub license: Option<String>,
    /// 兼容性声明。
    pub compatibility: Option<String>,
    /// 来源目录或 `builtin:<name>` 标识。
    pub provenance: String,
}

/// `skill.list` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SkillListParams {
    /// 已注册项目标识。
    pub project_id: String,
}

/// `skill.list` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SkillListResult {
    /// 可见技能列表。
    pub skills: Vec<SkillDescriptor>,
}

/// `skill.load` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SkillLoadParams {
    /// 已注册项目标识。
    pub project_id: String,
    /// 技能名。
    pub name: String,
}

/// `skill.load` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SkillLoadResult {
    /// 技能元数据。
    pub skill: SkillDescriptor,
    /// 正文。
    pub body: String,
    /// `references/` 资源列表。
    pub references: Vec<String>,
    /// `scripts/` 资源列表。
    pub scripts: Vec<String>,
}
