//! 设置页、单行输入与终端面板的键位处理。

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::effect::Effect;
use super::effect_extra::EffectExt;
use super::keymap::{KeyAction, binding_to_string};
use super::modal::{Overlay, PromptPurpose, PromptState, SettingsTab};
use super::settings::LocalSettings;
use super::state::AppState;
use crate::i18n::{LocalizedText, Text};
use crate::theme::ThemeMode;

/// 本地设置项数量。
const LOCAL_SETTING_COUNT: usize = 8;
/// 刷新间隔可选项（毫秒）。
const TICK_CHOICES_MS: [u64; 4] = [100, 250, 500, 1000];

/// 设置页按键。
pub fn handle_settings(
    state: &mut AppState,
    key: KeyEvent,
    mut tab: SettingsTab,
    mut selected: usize,
) -> Vec<Effect> {
    match key.code {
        KeyCode::Esc => {
            state.overlay = None;
            return Vec::new();
        }
        KeyCode::Tab | KeyCode::BackTab => {
            tab = match tab {
                SettingsTab::Local => SettingsTab::Core,
                SettingsTab::Core => SettingsTab::Keymap,
                SettingsTab::Keymap => SettingsTab::Local,
            };
            selected = 0;
            if tab == SettingsTab::Core && state.config_definitions.is_empty() {
                state.overlay = Some(Overlay::Settings { tab, selected });
                return vec![Effect::Extra(EffectExt::LoadConfigDefinitions)];
            }
        }
        KeyCode::Up => selected = selected.saturating_sub(1),
        KeyCode::Down => {
            let count = tab_count(state, tab);
            selected = (selected + 1).min(count.saturating_sub(1));
        }
        KeyCode::Enter => {
            state.overlay = Some(Overlay::Settings { tab, selected });
            return activate_setting(state, tab, selected);
        }
        _ => {}
    }
    state.overlay = Some(Overlay::Settings { tab, selected });
    Vec::new()
}

fn tab_count(state: &AppState, tab: SettingsTab) -> usize {
    match tab {
        SettingsTab::Local => LOCAL_SETTING_COUNT,
        SettingsTab::Core => state.config_definitions.len(),
        SettingsTab::Keymap => KeyAction::ALL.len(),
    }
}

fn activate_setting(state: &mut AppState, tab: SettingsTab, selected: usize) -> Vec<Effect> {
    match tab {
        SettingsTab::Local => toggle_local_setting(state, selected),
        SettingsTab::Core => {
            let Some(definition) = state.config_definitions.get(selected) else {
                return Vec::new();
            };
            let key = definition.config_key.clone();
            let session_id = state
                .active
                .as_ref()
                .map(|active| active.session.id.clone());
            vec![Effect::Extra(EffectExt::LoadConfigValue {
                key,
                session_id,
            })]
        }
        SettingsTab::Keymap => {
            let Some(action) = KeyAction::ALL.get(selected) else {
                return Vec::new();
            };
            let current = state
                .keymap
                .binding_of(*action)
                .map(binding_to_string)
                .unwrap_or_else(|| super::keymap::default_binding(*action).to_owned());
            state.overlay = Some(Overlay::Prompt(PromptState::new(
                PromptPurpose::EditKeyBinding {
                    action: action.name().to_owned(),
                },
                Text::PromptKeyBinding,
                current,
            )));
            Vec::new()
        }
    }
}

fn toggle_local_setting(state: &mut AppState, selected: usize) -> Vec<Effect> {
    match selected {
        0 => {
            let next = state.theme.toggle();
            state.apply_theme(next);
        }
        1 => {
            let next = state.locale.toggle();
            state.apply_locale(next);
        }
        2 => {
            state.settings.vim_mode = !state.settings.vim_mode;
            if !state.settings.vim_mode {
                state.vim.reset();
            }
        }
        3 => state.settings.reduced_motion = !state.settings.reduced_motion,
        4 => state.settings.screen_reader = !state.settings.screen_reader,
        5 => state.settings.notifications = !state.settings.notifications,
        6 => state.settings.auto_follow = !state.settings.auto_follow,
        7 => {
            state.settings.tick_ms = next_tick_choice(state.settings.tick_ms);
        }
        _ => return Vec::new(),
    }
    vec![Effect::Extra(EffectExt::SaveSettings(Box::new(
        state.settings.clone(),
    )))]
}

fn next_tick_choice(current: u64) -> u64 {
    TICK_CHOICES_MS
        .into_iter()
        .find(|choice| *choice > current)
        .unwrap_or(TICK_CHOICES_MS[0])
}

/// 单行输入浮层按键。
pub fn handle_prompt(state: &mut AppState, key: KeyEvent, mut prompt: PromptState) -> Vec<Effect> {
    match key.code {
        KeyCode::Esc => {
            state.overlay = None;
            return Vec::new();
        }
        KeyCode::Enter => {
            return super::commands_extra::submit_prompt(state, prompt);
        }
        KeyCode::Char(character)
            if !key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
        {
            prompt.insert_str(&character.to_string());
        }
        KeyCode::Backspace => prompt.backspace(),
        KeyCode::Delete => prompt.delete(),
        KeyCode::Left => prompt.cursor = prompt.cursor.saturating_sub(1),
        KeyCode::Right => {
            let count = prompt.value.chars().count();
            if prompt.cursor < count {
                prompt.cursor += 1;
            }
        }
        KeyCode::Home => prompt.cursor = 0,
        KeyCode::End => prompt.cursor = prompt.value.chars().count(),
        _ => {}
    }
    state.overlay = Some(Overlay::Prompt(prompt));
    Vec::new()
}

/// 终端面板按键。
pub fn handle_terminal(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if state.terminal.input_mode {
        if key.code == KeyCode::Esc && key.modifiers == KeyModifiers::NONE {
            state.terminal.input_mode = false;
            state.overlay = Some(Overlay::Terminal);
            return Vec::new();
        }
        let effects = forward_terminal_key(state, key);
        state.overlay = Some(Overlay::Terminal);
        return effects;
    }
    match key.code {
        KeyCode::Esc => {
            state.overlay = None;
            state.terminal.input_mode = false;
            Vec::new()
        }
        KeyCode::Char('i') | KeyCode::Enter => {
            state.terminal.input_mode = true;
            state.overlay = Some(Overlay::Terminal);
            Vec::new()
        }
        KeyCode::Tab | KeyCode::Down => {
            state.terminal.next_tab();
            state.overlay = Some(Overlay::Terminal);
            Vec::new()
        }
        KeyCode::Up => {
            let count = state.terminal.tabs.len();
            if count > 0 {
                state.terminal.active = (state.terminal.active + count - 1) % count;
            }
            state.overlay = Some(Overlay::Terminal);
            Vec::new()
        }
        KeyCode::Char('n') => {
            let effects = vec![super::update_extra::spawn_terminal_effect(state, None)];
            state.overlay = Some(Overlay::Terminal);
            effects
        }
        KeyCode::Char('x') => {
            let effects = terminal_close(state, true);
            state.overlay = Some(Overlay::Terminal);
            effects
        }
        KeyCode::Char('r') => {
            let effects = terminal_close(state, false);
            state.overlay = Some(Overlay::Terminal);
            effects
        }
        _ => {
            state.overlay = Some(Overlay::Terminal);
            Vec::new()
        }
    }
}

fn terminal_close(state: &mut AppState, kill: bool) -> Vec<Effect> {
    let Some(tab) = state.terminal.current() else {
        state.set_notice(Text::NoticeTerminalNoTabs);
        return Vec::new();
    };
    let terminal_id = tab.id().to_owned();
    if kill {
        vec![Effect::Extra(EffectExt::TerminalKill { terminal_id })]
    } else {
        vec![Effect::Extra(EffectExt::TerminalRemove { terminal_id })]
    }
}

fn forward_terminal_key(state: &AppState, key: KeyEvent) -> Vec<Effect> {
    let Some(tab) = state.terminal.current() else {
        return Vec::new();
    };
    let Some(bytes) = encode_terminal_key(&key) else {
        return Vec::new();
    };
    vec![Effect::Extra(EffectExt::TerminalWrite {
        terminal_id: tab.id().to_owned(),
        data_base64: STANDARD.encode(bytes),
    })]
}

/// 把按键事件编码为终端输入字节序列。
pub fn encode_terminal_key(key: &KeyEvent) -> Option<Vec<u8>> {
    let bytes: Vec<u8> = match key.code {
        KeyCode::Char(character) if key.modifiers.contains(KeyModifiers::CONTROL) => {
            ctrl_byte(character).into_iter().collect()
        }
        KeyCode::Char(character) => character.to_string().into_bytes(),
        KeyCode::Enter => b"\r".to_vec(),
        KeyCode::Tab => b"\t".to_vec(),
        KeyCode::BackTab => b"\x1b[Z".to_vec(),
        KeyCode::Backspace => vec![0x7f],
        KeyCode::Delete => b"\x1b[3~".to_vec(),
        KeyCode::Up => b"\x1b[A".to_vec(),
        KeyCode::Down => b"\x1b[B".to_vec(),
        KeyCode::Right => b"\x1b[C".to_vec(),
        KeyCode::Left => b"\x1b[D".to_vec(),
        KeyCode::Home => b"\x1b[H".to_vec(),
        KeyCode::End => b"\x1b[F".to_vec(),
        KeyCode::PageUp => b"\x1b[5~".to_vec(),
        KeyCode::PageDown => b"\x1b[6~".to_vec(),
        KeyCode::Esc => return None,
        _ => return None,
    };
    Some(bytes)
}

fn ctrl_byte(character: char) -> Option<u8> {
    let lower = character.to_ascii_lowercase();
    let value = lower as u8;
    if value.is_ascii_lowercase() {
        Some(value & 0x1f)
    } else {
        None
    }
}

/// 解析配置值文本（JSON 优先；否则按字符串处理）。
pub fn parse_config_value(raw: &str) -> serde_json::Value {
    serde_json::from_str(raw).unwrap_or_else(|_| serde_json::Value::String(raw.to_owned()))
}

/// 解析 `/cd` 路径：仅接受存在的目录，返回规范绝对路径。
pub fn resolve_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = std::path::PathBuf::from(trimmed);
    if !candidate.is_dir() {
        return None;
    }
    candidate
        .canonicalize()
        .ok()
        .map(|path| path.to_string_lossy().into_owned())
}

/// 设置键位覆盖并重建键位表。
pub fn apply_key_binding(state: &mut AppState, action: &str, raw: &str) -> bool {
    if super::keymap::parse_binding(raw).is_none() {
        state.set_notice(Text::NoticeInvalidValue);
        return false;
    }
    state
        .settings
        .keymap
        .insert(action.to_owned(), raw.trim().to_owned());
    state.rebuild_keymap();
    true
}

/// 本地设置项展示值文本。
pub fn local_setting_value(state: &AppState, index: usize) -> String {
    let settings: &LocalSettings = &state.settings;
    match index {
        0 => state.theme.name().to_owned(),
        1 => state.locale.as_str().to_owned(),
        2 => bool_label(settings.vim_mode, state.locale).to_owned(),
        3 => bool_label(settings.reduced_motion, state.locale).to_owned(),
        4 => bool_label(settings.screen_reader, state.locale).to_owned(),
        5 => bool_label(settings.notifications, state.locale).to_owned(),
        6 => bool_label(settings.auto_follow, state.locale).to_owned(),
        7 => format!("{} ms", settings.effective_tick_ms()),
        _ => String::new(),
    }
}

fn bool_label(value: bool, locale: crate::i18n::Locale) -> &'static str {
    let key = if value { Text::LabelOn } else { Text::LabelOff };
    crate::i18n::text(locale, key)
}

/// 本地设置项标题文案键。
pub const fn local_setting_label(index: usize) -> Text {
    match index {
        0 => Text::LabelTheme,
        1 => Text::LabelLocale,
        2 => Text::LabelVimMode,
        3 => Text::LabelReducedMotion,
        4 => Text::LabelScreenReader,
        5 => Text::LabelNotifications,
        6 => Text::LabelAutoFollow,
        _ => Text::LabelTickMs,
    }
}

/// 当前主题名（用于测试）。
pub fn current_theme_name(state: &AppState) -> &'static str {
    state.theme.name()
}

/// 兼容：`ThemeMode` 全量列表（测试用）。
pub const fn theme_names() -> [&'static str; 3] {
    [
        ThemeMode::Dark.name(),
        ThemeMode::Light.name(),
        ThemeMode::HighContrast.name(),
    ]
}

/// 校验提示：供 reducers 复用。
pub fn invalid_value_notice() -> LocalizedText {
    LocalizedText::new(Text::NoticeInvalidValue)
}
