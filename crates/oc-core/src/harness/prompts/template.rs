//! 系统提示词模板：元数据 + 正文 + 变量占位符。

use serde::{Deserialize, Serialize};

/// 模板分类（对应模式/场景，供桌面端选择）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PromptCategory {
    /// 编码模式。
    Code,
    /// 设计模式。
    Design,
    /// 办公/写作模式。
    Work,
    /// 通用助手。
    General,
}

impl PromptCategory {
    /// 稳定配置值。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Code => "code",
            Self::Design => "design",
            Self::Work => "work",
            Self::General => "general",
        }
    }
}

/// 系统提示词模板。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptTemplate {
    /// 稳定标识（配置 `harness.prompt_template` 取值）。
    pub id: String,
    /// 展示名称。
    pub name: String,
    /// 适用场景说明。
    pub description: String,
    /// 分类。
    pub category: PromptCategory,
    /// 模板正文；支持 `{{workspace}}`、`{{platform}}`、`{{identity}}` 占位符。
    pub body: String,
}

/// 模板渲染变量。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PromptVariables {
    /// 会话工作区路径。
    pub workspace: String,
    /// 运行平台（`windows`/`macos`/`linux`）。
    pub platform: String,
    /// 用户身份/偏好补充（`harness.identity_prompt`）。
    pub identity: String,
}

impl PromptVariables {
    /// 按当前编译目标推断平台名。
    pub fn detect_platform() -> &'static str {
        if cfg!(windows) {
            "windows"
        } else if cfg!(target_os = "macos") {
            "macos"
        } else {
            "linux"
        }
    }
}
