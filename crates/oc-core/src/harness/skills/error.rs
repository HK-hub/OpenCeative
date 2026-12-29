//! Skill 加载错误。

/// Skill 目录扫描与加载错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SkillError {
    /// 技能不存在。
    #[error("未找到技能：{0}")]
    NotFound(String),
    /// frontmatter 缺失或无法解析。
    #[error("技能 frontmatter 无效：{0}")]
    InvalidFrontmatter(String),
    /// 缺少必需字段。
    #[error("技能缺少必需字段：{0}")]
    MissingField(&'static str),
    /// 文件读取失败。
    #[error("技能读取失败：{0}")]
    Io(String),
    /// 资源路径越出技能目录。
    #[error("技能资源路径超出技能目录：{0}")]
    PathOutsideSkill(String),
}
