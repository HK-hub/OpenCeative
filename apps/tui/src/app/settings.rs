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
/// 本地标签页最多记住的会话数。
pub const MAX_OPEN_TABS: usize = 16;
/// 自动恢复草稿最多保留的会话数。
pub const MAX_SESSION_DRAFTS: usize = 64;
/// 单条自动恢复草稿的字节上限（1 MiB）。
pub const MAX_SESSION_DRAFT_BYTES: usize = 1_024 * 1_024;
/// 命令面板最多记住的最近命令数。
pub const MAX_RECENT_COMMANDS: usize = 16;
/// 文件 frecency 最多保留的条目数。
pub const MAX_FILE_FRECENCY: usize = 256;
/// 文件 frecency 的半衰期（7 天）。
pub const FRECENCY_HALF_LIFE_MS: u64 = 7 * 24 * 60 * 60 * 1_000;

/// 单个文件的 frecency 记录。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FileFrecencyEntry {
    /// 最近周期内被接受补全的次数。
    pub count: u32,
    /// 最近一次使用时间，UTC Unix 毫秒。
    pub last_used_ms: u64,
}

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
    /// 打开的会话标签页（会话标识，按打开顺序）。
    pub open_tabs: Vec<String>,
    /// 会话草稿：会话标识 → 输入文本（不含附件与凭据）。
    pub session_drafts: BTreeMap<String, String>,
    /// 最近执行的命令名（最新在前）。
    pub recent_commands: Vec<String>,
    /// 文件补全 frecency：`session_id/path` → 计数与最近使用时间。
    pub file_frecency: BTreeMap<String, FileFrecencyEntry>,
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
            open_tabs: Vec::new(),
            session_drafts: BTreeMap::new(),
            recent_commands: Vec::new(),
            file_frecency: BTreeMap::new(),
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

    /// 记录一次命令执行；返回最近命令列表是否发生变化。
    pub fn record_command(&mut self, command: &str) -> bool {
        if self.recent_commands.first().map(String::as_str) == Some(command) {
            return false;
        }
        self.recent_commands.retain(|existing| existing != command);
        self.recent_commands.insert(0, command.to_owned());
        self.recent_commands.truncate(MAX_RECENT_COMMANDS);
        true
    }

    /// 保存会话草稿；空草稿等价于删除，返回设置是否变化。
    pub fn set_session_draft(&mut self, session_id: &str, text: &str) -> bool {
        if text.is_empty() {
            return self.clear_session_draft(session_id);
        }
        if text.len() > MAX_SESSION_DRAFT_BYTES {
            return false;
        }
        if self
            .session_drafts
            .get(session_id)
            .is_some_and(|existing| existing == text)
        {
            return false;
        }
        self.session_drafts
            .insert(session_id.to_owned(), text.to_owned());
        while self.session_drafts.len() > MAX_SESSION_DRAFTS {
            let Some(key) = self
                .session_drafts
                .keys()
                .find(|key| key.as_str() != session_id)
                .cloned()
            else {
                break;
            };
            self.session_drafts.remove(&key);
        }
        true
    }

    /// 删除会话草稿；返回是否实际删除。
    pub fn clear_session_draft(&mut self, session_id: &str) -> bool {
        self.session_drafts.remove(session_id).is_some()
    }

    /// 读取会话草稿。
    pub fn session_draft(&self, session_id: &str) -> Option<&str> {
        self.session_drafts.get(session_id).map(String::as_str)
    }

    /// 记录一次文件补全接受；返回 frecency 表是否变化。
    pub fn record_file_use(&mut self, session_id: &str, path: &str, now_ms: u64) -> bool {
        let key = file_frecency_key(session_id, path);
        let entry = self.file_frecency.entry(key).or_default();
        entry.count = entry.count.saturating_add(1);
        entry.last_used_ms = now_ms;
        while self.file_frecency.len() > MAX_FILE_FRECENCY {
            let Some(oldest) = self
                .file_frecency
                .iter()
                .min_by(|left, right| {
                    left.1
                        .last_used_ms
                        .cmp(&right.1.last_used_ms)
                        .then_with(|| left.0.cmp(right.0))
                })
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            self.file_frecency.remove(&oldest);
        }
        true
    }

    /// 计算文件 frecency 加权分数（半衰期衰减）。
    pub fn file_frecency_score(&self, session_id: &str, path: &str, now_ms: u64) -> f64 {
        let key = file_frecency_key(session_id, path);
        let Some(entry) = self.file_frecency.get(&key) else {
            return 0.0;
        };
        let age = now_ms.saturating_sub(entry.last_used_ms);
        let decay = 0.5_f64.powf(age as f64 / FRECENCY_HALF_LIFE_MS as f64);
        f64::from(entry.count) * decay
    }
}

fn file_frecency_key(session_id: &str, path: &str) -> String {
    format!("{session_id}/{path}")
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
