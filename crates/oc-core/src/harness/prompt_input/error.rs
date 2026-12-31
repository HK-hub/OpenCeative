//! 提示词输入解析错误。
//!
//! 错误只包含路径、名称、限制与稳定分类，不回显文件正文、base64 或命令展开内容。

/// 提示词输入解析与材料化错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PromptInputError {
    /// 斜杠命令不存在。
    #[error("未知斜杠命令：/{0}")]
    CommandNotFound(String),
    /// 命令参数超过配置上限。
    #[error("命令参数超过最大长度 {max} 个字符")]
    CommandArgsTooLong {
        /// 最大字符数。
        max: usize,
    },
    /// `/skill` 缺少技能名。
    #[error("/skill 命令缺少技能名")]
    SkillNameRequired,
    /// `/skill` 指定的技能不存在。
    #[error("技能不存在：{0}")]
    SkillNotFound(String),
    /// Skill 正文超过配置上限。
    #[error("技能 {name} 正文共 {chars} 个字符，超过上限 {max}")]
    SkillTooLarge {
        /// 技能名。
        name: String,
        /// 实际字符数。
        chars: usize,
        /// 最大字符数。
        max: usize,
    },
    /// Skill 目录读取失败。
    #[error("加载技能 {name} 失败：{reason}")]
    SkillLoad {
        /// 技能名。
        name: String,
        /// 失败原因。
        reason: String,
    },
    /// 文件提及路径超出工作区。
    #[error("文件引用超出工作区范围：{0}")]
    PathOutsideWorkspace(String),
    /// 文件提及指向不存在的路径。
    #[error("引用的文件不存在：{0}")]
    FileNotFound(String),
    /// 引用的文件是二进制内容。
    #[error("引用的文件不是文本：{0}")]
    FileBinary(String),
    /// 引用的文件不是 UTF-8 文本。
    #[error("引用的文件不是有效 UTF-8 文本：{0}")]
    FileNotUtf8(String),
    /// 引用的文件超过大小上限。
    #[error("引用的文件 {path} 超过大小上限 {max} 字节")]
    FileTooLarge {
        /// 展示路径。
        path: String,
        /// 最大字节数。
        max: usize,
    },
    /// 空媒体文件无法作为多模态附件。
    #[error("引用的媒体文件为空：{0}")]
    FileEmpty(String),
    /// 行范围无效。
    #[error("文件 {path} 的行范围无效：{reason}")]
    InvalidLineRange {
        /// 展示路径。
        path: String,
        /// 原因。
        reason: String,
    },
    /// 文件提及数量超过上限。
    #[error("文件引用数量超过上限 {0}")]
    TooManyFiles(usize),
    /// Skill 提及数量超过上限。
    #[error("Skill 引用数量超过上限 {0}")]
    TooManySkills(usize),
    /// 附件总数超过上限。
    #[error("附件总数超过上限 {0}")]
    TooManyAttachments(usize),
    /// 内联文本总量超过上限。
    #[error("内联文件内容总大小超过上限 {0} 字节")]
    TotalInlineBytesExceeded(usize),
    /// 文件系统或命令目录读取失败。
    #[error("提示词输入读取失败：{0}")]
    Io(String),
}
