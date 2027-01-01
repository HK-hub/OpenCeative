//! TUI 权限模式取值与循环。
//!
//! 取值必须与 Core 的 `permission.mode` 配置枚举一致；
//! 这里集中定义，避免命令层与状态层散落字符串字面量。

/// 会话权限模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PermissionMode {
    /// 默认：按规则与审批策略执行。
    #[default]
    Default,
    /// 自动接受编辑类工具。
    AcceptEdits,
    /// 计划模式：只读，不执行副作用。
    Plan,
    /// 跳过审批。
    Bypass,
}

/// 循环顺序（命令 `/permissions` 依次切换）。
const ORDER: [PermissionMode; 4] = [
    PermissionMode::Default,
    PermissionMode::AcceptEdits,
    PermissionMode::Plan,
    PermissionMode::Bypass,
];

impl PermissionMode {
    /// Core 配置值。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::AcceptEdits => "accept_edits",
            Self::Plan => "plan",
            Self::Bypass => "bypass",
        }
    }

    /// 解析配置值；未知取值返回 `None`。
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        ORDER.into_iter().find(|mode| mode.as_str() == raw.trim())
    }

    /// 下一个模式（循环）。
    #[must_use]
    pub fn next(self) -> Self {
        let position = ORDER
            .iter()
            .position(|mode| *mode == self)
            .unwrap_or_default();
        ORDER[(position + 1) % ORDER.len()]
    }

    /// 全部取值。
    #[must_use]
    pub const fn all() -> &'static [PermissionMode; 4] {
        &ORDER
    }
}
