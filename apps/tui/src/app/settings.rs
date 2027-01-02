//! 本地 TUI 偏好（`~/.opencreative/tui/settings.json`）。
//!
//! 仅存放纯客户端偏好（主题、语言、键位覆盖、帧率/刷新间隔、vim 模式、
//! 减少动画、屏幕阅读器线性模式、桌面通知、自动跟随）；凭据与 Core 配置
//! 一律走配置中心，禁止写入本文件。

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::i18n::Locale;
use crate::theme::ThemeMode;

/// 默认刷新间隔（毫秒）。
pub const DEFAULT_TICK_MS: u64 = 250;
/// 刷新间隔下限，避免 TUI 空转占满 CPU。
pub const MIN_TICK_MS: u64 = 50;
/// 刷新间隔上限。
pub const MAX_TICK_MS: u64 = 2_000;
/// 设置目录名。
const TUI_DIR: &str = "tui";
/// 设置文件名。
const SETTINGS_FILE: &str = "settings.json";

/// 本地 TUI 偏好。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalSettings {
    /// 主题名（`dark` / `light` / `high-contrast`）。
    pub theme: String,
    /// 语言（`zh-CN` / `en-US`）。
    pub locale: String,
    /// vim 输入模式。
    pub vim_mode: bool,
    /// 减少动画（关闭动态指示）。
    pub reduced_motion: bool,
    /// 屏幕阅读器友好的线性文本渲染。
    pub screen_reader: bool,
    /// turn 结束时发送桌面通知（终端 OSC）。
    pub notifications: bool,
    /// 转录自动跟随底部。
    pub auto_follow: bool,
    /// 主循环 tick 间隔（毫秒）。
    pub tick_ms: u64,
    /// 键位覆盖：动作名 → 按键串（如 `palette = "ctrl+p"`）。
    pub keymap: BTreeMap<String, String>,
    /// 状态栏条目有序列表（稳定 id，见 `status_line::StatusItem`）；为空时使用默认顺序。
    pub status_line: Vec<String>,
    /// 输入草稿暂存（名称 → 文本）；不含凭据，仅保存用户主动暂存的输入。
    pub stashes: BTreeMap<String, String>,
    /// 当前模型推理强度（`minimal` / `low` / `medium` / `high` / `xhigh`）；`None` 表示不覆盖。
    pub reasoning_effort: Option<String>,
    /// 推理强度配置键（会话作用域）。
    pub reasoning_effort_key: String,
}

impl Default for LocalSettings {
    fn default() -> Self {
        Self {
            theme: "dark".to_owned(),
            locale: Locale::default().as_str().to_owned(),
            vim_mode: false,
            reduced_motion: false,
            screen_reader: false,
            notifications: true,
            auto_follow: true,
            tick_ms: DEFAULT_TICK_MS,
            keymap: BTreeMap::new(),
            status_line: Vec::new(),
            stashes: BTreeMap::new(),
            reasoning_effort: None,
            reasoning_effort_key: "harness.reasoning_effort".to_owned(),
        }
    }
}

impl LocalSettings {
    /// 解析主题名；非法值回落默认主题。
    pub fn theme_mode(&self) -> ThemeMode {
        ThemeMode::parse(&self.theme).unwrap_or_default()
    }

    /// 解析语言；非法值回落默认语言。
    pub fn locale_value(&self) -> Locale {
        Locale::parse(&self.locale).unwrap_or_default()
    }

    /// 生效的刷新间隔（夹取到合法范围）。
    pub fn effective_tick_ms(&self) -> u64 {
        self.tick_ms.clamp(MIN_TICK_MS, MAX_TICK_MS)
    }

    /// 设置主题名。
    pub fn set_theme(&mut self, theme: ThemeMode) {
        self.theme = theme.name().to_owned();
    }

    /// 设置语言。
    pub fn set_locale(&mut self, locale: Locale) {
        self.locale = locale.as_str().to_owned();
    }
}

/// 默认设置文件路径：`<HOME>/.opencreative/tui/settings.json`。
pub fn settings_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(
        PathBuf::from(home)
            .join(".opencreative")
            .join(TUI_DIR)
            .join(SETTINGS_FILE),
    )
}

/// 读取本地设置；文件缺失或损坏时回落默认值（不阻断启动）。
pub fn load_settings() -> LocalSettings {
    let Some(path) = settings_path() else {
        return LocalSettings::default();
    };
    let Ok(content) = std::fs::read_to_string(&path) else {
        return LocalSettings::default();
    };
    serde_json::from_str(&content).unwrap_or_default()
}

/// 写入本地设置（自动创建目录）。
pub fn save_settings(settings: &LocalSettings) -> std::io::Result<()> {
    let Some(path) = settings_path() else {
        return Ok(());
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(settings).map_err(std::io::Error::other)?;
    std::fs::write(path, json)
}
