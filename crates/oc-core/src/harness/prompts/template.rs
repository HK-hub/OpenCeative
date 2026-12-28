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
    /// 当前 UTC 日期（`YYYY-MM-DD`），用于 `{{date}}` 占位符。
    pub date: String,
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

    /// 以系统当前时间生成 UTC 日期字符串。
    pub fn today_utc() -> String {
        let seconds = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or_default();
        format_utc_date(seconds)
    }
}

/// 把 Unix 秒转为 `YYYY-MM-DD`（UTC），使用 Howard Hinnant 的 civil-from-days 算法。
pub fn format_utc_date(unix_seconds: u64) -> String {
    let days = (unix_seconds / 86_400) as i64;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}")
}
