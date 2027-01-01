//! TUI 语义色主题（dark/light）。

use ratatui::style::Color;

/// 主题模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    /// 深色终端背景。
    #[default]
    Dark,
    /// 浅色终端背景。
    Light,
}

impl ThemeMode {
    /// 切换主题。
    pub fn toggle(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }

    /// 解析命令行/配置中的主题名。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "dark" => Some(Self::Dark),
            "light" => Some(Self::Light),
            _ => None,
        }
    }
}

/// 语义色板；组件只使用角色名，不散落十六进制色值。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    /// 背景。
    pub bg: Color,
    /// 主文本。
    pub fg: Color,
    /// 次要文本。
    pub muted: Color,
    /// 强调色/焦点。
    pub accent: Color,
    /// 成功状态。
    pub success: Color,
    /// 警告状态。
    pub warning: Color,
    /// 错误状态。
    pub error: Color,
    /// 边框。
    pub border: Color,
    /// 用户消息。
    pub user: Color,
    /// 助手消息。
    pub assistant: Color,
    /// 工具卡片。
    pub tool: Color,
    /// 选中行背景。
    pub selection_bg: Color,
}

impl Palette {
    /// 按模式返回色板。
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self {
                bg: Color::Reset,
                fg: Color::Reset,
                muted: Color::DarkGray,
                accent: Color::Cyan,
                success: Color::Green,
                warning: Color::Yellow,
                error: Color::Red,
                border: Color::DarkGray,
                user: Color::Blue,
                assistant: Color::Green,
                tool: Color::Magenta,
                selection_bg: Color::DarkGray,
            },
            ThemeMode::Light => Self {
                bg: Color::Reset,
                fg: Color::Black,
                muted: Color::Gray,
                accent: Color::Blue,
                success: Color::Green,
                warning: Color::Yellow,
                error: Color::Red,
                border: Color::Gray,
                user: Color::Blue,
                assistant: Color::Green,
                tool: Color::Magenta,
                selection_bg: Color::Gray,
            },
        }
    }
}
