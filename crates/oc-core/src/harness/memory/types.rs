//! 记忆领域值对象：作用域、类型、条目、写入草稿与检索请求/命中。
//!
//! 记忆与消息历史是两条独立数据面：记忆可覆盖、可删除，消息历史只追加。

/// 记忆作用域；决定召回时可见的范围。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MemoryScope {
    /// 跨项目共享的用户级记忆。
    User,
    /// 绑定单个工作区目录的项目级记忆。
    Project,
    /// 仅在单个会话内可见的记忆。
    Session,
}

impl MemoryScope {
    /// 返回稳定字符串（用于持久化与工具参数）。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Project => "project",
            Self::Session => "session",
        }
    }

    /// 解析作用域字符串；未知值返回 `None`。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "user" => Some(Self::User),
            "project" => Some(Self::Project),
            "session" => Some(Self::Session),
            _ => None,
        }
    }
}

/// 记忆类型；用于召回展示与后续按类型过滤。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MemoryKind {
    /// 用户偏好（风格、语言、习惯）。
    Preference,
    /// 稳定事实（技术栈、目录约定、环境约束）。
    Fact,
    /// 已确认的决策及其理由。
    Decision,
    /// 可复用的操作步骤。
    Procedure,
}

impl MemoryKind {
    /// 返回稳定字符串（用于持久化与工具参数）。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Preference => "preference",
            Self::Fact => "fact",
            Self::Decision => "decision",
            Self::Procedure => "procedure",
        }
    }

    /// 解析类型字符串；未知值返回 `None`。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "preference" => Some(Self::Preference),
            "fact" => Some(Self::Fact),
            "decision" => Some(Self::Decision),
            "procedure" => Some(Self::Procedure),
            _ => None,
        }
    }
}

/// 记忆来源；用于区分主动写入、自动提炼与导入。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemorySource {
    /// agent 通过 `remember` 工具主动写入。
    Tool,
    /// 后台提炼流程写入（当前未启用）。
    Auto,
    /// 导入或迁移写入。
    Import,
}

impl MemorySource {
    /// 返回稳定字符串（用于持久化）。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tool => "tool",
            Self::Auto => "auto",
            Self::Import => "import",
        }
    }

    /// 解析来源字符串；未知值返回 `None`。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "tool" => Some(Self::Tool),
            "auto" => Some(Self::Auto),
            "import" => Some(Self::Import),
            _ => None,
        }
    }
}

/// 记忆可信度；自动提炼的结论默认标记为推断。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryTrust {
    /// 用户明确确认或工具直接写入。
    Verified,
    /// 自动推断，可能过期。
    Inferred,
}

impl MemoryTrust {
    /// 返回稳定字符串（用于持久化）。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::Inferred => "inferred",
        }
    }

    /// 解析可信度字符串；未知值返回 `None`。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "verified" => Some(Self::Verified),
            "inferred" => Some(Self::Inferred),
            _ => None,
        }
    }
}
