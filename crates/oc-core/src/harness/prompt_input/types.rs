//! 提示词输入请求与材料化结果。

use std::path::PathBuf;

use oc_protocol::MessageAttachment;

use super::settings::PromptInputSettings;

/// 一次提示词输入材料化请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptInputRequest {
    /// 用户原始提示词文本。
    pub text: String,
    /// 客户端显式传入的多模态附件。
    pub attachments: Vec<MessageAttachment>,
    /// 本次 turn 的生效工作目录（路径安全根）。
    pub cwd: PathBuf,
    /// 本次 turn 显式授权的附加目录（仅绝对路径可进入）。
    pub additional_dirs: Vec<PathBuf>,
    /// 已校验的提示词输入设置快照。
    pub settings: PromptInputSettings,
}

/// 显式 Skill 调用产生的激活作用域。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptSkillActivation {
    /// Skill 名称。
    pub name: String,
    /// frontmatter `allowed-tools`（为空表示不收窄）。
    pub allowed_tools: Vec<String>,
    /// 可选模型覆盖。
    pub model: Option<String>,
}

/// 材料化后的用户输入。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPromptInput {
    /// skills 块 → 用户文本 → files 块。
    pub text: String,
    /// 显式附件 + `@image`/`@pdf` 解析出的附件。
    pub attachments: Vec<MessageAttachment>,
    /// 需要注入 LoopState 的显式 Skill 激活作用域。
    pub skills: Vec<PromptSkillActivation>,
}
