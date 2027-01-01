//! 语言区域定义与解析。

/// 语言区域。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Locale {
    /// 简体中文。
    #[default]
    ZhCn,
    /// 英文（美国）。
    EnUs,
}

impl Locale {
    /// 解析命令行/配置中的语言名，未知语言返回 `None`。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "zh" | "zh-cn" | "zh_cn" => Some(Self::ZhCn),
            "en" | "en-us" | "en_us" => Some(Self::EnUs),
            _ => None,
        }
    }

    /// 循环切换到下一语言。
    #[must_use]
    pub fn toggle(self) -> Self {
        match self {
            Self::ZhCn => Self::EnUs,
            Self::EnUs => Self::ZhCn,
        }
    }

    /// 返回用于展示与配置持久化的语言标识。
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ZhCn => "zh-CN",
            Self::EnUs => "en-US",
        }
    }
}
