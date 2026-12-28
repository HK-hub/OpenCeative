//! 内置系统提示词模板枚举：每类场景可含多套风格模板。
//!
//! - `code` / `design` / `work` / `general`：本项目自写，贴合本地工具与中文协作习惯。
//! - `claude-code`：取自 `references/system-prompts-leaks/Anthropic/claude-code`
//!   （快照 `b805324`）的 Claude Code 系统提示词（不含工具说明段），仅把日期替换为
//!   `{{date}}` 变量。
//! - `codex`：取自同一快照 `OpenAI/Codex/old/gpt-5.2-codex.md`，把 `{{ personality }}`
//!   插槽映射为 `{{identity}}`。
//! - `opencode`：取自本地 `references/opencode` 的 `runner/prompt/system.txt` 原文。
//!
//! 这些模板作为**可选项**提供（由 `harness.prompt_template` 选择），默认仍是自写 `code`。

use super::template::{PromptCategory, PromptTemplate};

/// 内置模板枚举：同类别可有多个变体。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BuiltinPrompt {
    /// 本项目默认编码模板。
    Code,
    /// Claude Code 风格编码模板（参考快照原文）。
    ClaudeCode,
    /// Codex 风格编码模板（参考快照原文）。
    Codex,
    /// OpenCode 风格编码模板（参考快照原文）。
    Opencode,
    /// 本项目设计模板。
    Design,
    /// 本项目办公模板。
    Work,
    /// 本项目通用模板。
    General,
}

impl BuiltinPrompt {
    /// 全部内置模板（按此顺序注册，列表稳定）。
    pub const ALL: [Self; 7] = [
        Self::Code,
        Self::ClaudeCode,
        Self::Codex,
        Self::Opencode,
        Self::Design,
        Self::Work,
        Self::General,
    ];

    /// 配置值 / 模板标识。
    pub fn id(self) -> &'static str {
        match self {
            Self::Code => "code",
            Self::ClaudeCode => "claude-code",
            Self::Codex => "codex",
            Self::Opencode => "opencode",
            Self::Design => "design",
            Self::Work => "work",
            Self::General => "general",
        }
    }

    /// 展示名称。
    pub fn name(self) -> &'static str {
        match self {
            Self::Code => "编码助手（OpenCreative）",
            Self::ClaudeCode => "Claude Code 风格",
            Self::Codex => "Codex 风格",
            Self::Opencode => "OpenCode 风格",
            Self::Design => "设计助手",
            Self::Work => "办公助手",
            Self::General => "通用助手",
        }
    }

    /// 场景说明。
    pub fn description(self) -> &'static str {
        match self {
            Self::Code => "默认编码模板：先理解再修改，验证后交付",
            Self::ClaudeCode => {
                "参考 Claude Code 系统提示词（分节：Harness/记忆/环境/上下文/交付）"
            }
            Self::Codex => "参考 Codex 系统提示词（personality 插槽 + 输出格式 + 编辑约束）",
            Self::Opencode => "参考 OpenCode 系统提示词（Harness/沟通/仓库约定 + 工具指引占位）",
            Self::Design => "界面/体验与设计系统：约束、组件、可访问性与交付说明",
            Self::Work => "文档、资料整理、计划与沟通：结构化输出与事实核对",
            Self::General => "通用助手：清晰、克制、先问清再回答",
        }
    }

    /// 分类。
    pub fn category(self) -> PromptCategory {
        match self {
            Self::Code | Self::ClaudeCode | Self::Codex | Self::Opencode => PromptCategory::Code,
            Self::Design => PromptCategory::Design,
            Self::Work => PromptCategory::Work,
            Self::General => PromptCategory::General,
        }
    }

    /// 模板正文（编译期内嵌，避免运行时 IO）。
    pub fn body(self) -> &'static str {
        match self {
            Self::Code => include_str!("templates/code.md"),
            Self::ClaudeCode => include_str!("templates/claude-code.md"),
            Self::Codex => include_str!("templates/codex.md"),
            Self::Opencode => include_str!("templates/opencode.md"),
            Self::Design => include_str!("templates/design.md"),
            Self::Work => include_str!("templates/work.md"),
            Self::General => include_str!("templates/general.md"),
        }
    }

    /// 转换为注册表模板对象。
    pub fn template(self) -> PromptTemplate {
        PromptTemplate {
            id: self.id().to_owned(),
            name: self.name().to_owned(),
            description: self.description().to_owned(),
            category: self.category(),
            body: self.body().to_owned(),
        }
    }

    /// 从配置值解析。
    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|prompt| prompt.id() == id)
    }
}

/// 内置模板集合。
pub fn builtin_templates() -> Vec<PromptTemplate> {
    BuiltinPrompt::ALL
        .into_iter()
        .map(BuiltinPrompt::template)
        .collect()
}
