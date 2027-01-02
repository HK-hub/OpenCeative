//! 键位覆盖：把「动作名 → 按键串」映射为可匹配的按键绑定。
//!
//! 默认绑定表在 [`default_binding`] 集中定义；本地设置中的 `keymap`
//! 以动作名为键覆盖默认值，解析失败时保留默认绑定。

use std::collections::BTreeMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// 动作键位表中可覆盖的动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAction {
    /// 打开命令面板。
    Palette,
    /// 打开转录 pager。
    Transcript,
    /// 折叠/展开侧栏。
    ToggleSidebar,
    /// 清除提示。
    ClearNotice,
    /// 打开转录搜索。
    Search,
    /// 打开 Inbox 队列面板。
    Inbox,
    /// 打开设置页。
    Settings,
    /// 打开主题选择器。
    ThemePicker,
    /// 打开检查点（rewind）面板。
    Checkpoints,
    /// 搜索输入历史（Ctrl+R）。
    HistorySearch,
    /// 在外部编辑器中编辑当前输入。
    Editor,
    /// 暂存当前输入草稿（输入为空时恢复最近草稿）。
    Stash,
}

impl KeyAction {
    /// 全部可覆盖动作（顺序稳定）。
    pub const ALL: [KeyAction; 12] = [
        Self::Palette,
        Self::Transcript,
        Self::ToggleSidebar,
        Self::ClearNotice,
        Self::Search,
        Self::Inbox,
        Self::Settings,
        Self::ThemePicker,
        Self::Checkpoints,
        Self::HistorySearch,
        Self::Editor,
        Self::Stash,
    ];

    /// 设置文件中的动作名。
    pub const fn name(self) -> &'static str {
        match self {
            Self::Palette => "palette",
            Self::Transcript => "transcript",
            Self::ToggleSidebar => "sidebar",
            Self::ClearNotice => "clear_notice",
            Self::Search => "search",
            Self::Inbox => "inbox",
            Self::Settings => "settings",
            Self::ThemePicker => "theme",
            Self::Checkpoints => "checkpoints",
            Self::HistorySearch => "history_search",
            Self::Editor => "editor",
            Self::Stash => "stash",
        }
    }

    /// 按动作名查找。
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|action| action.name() == name)
    }
}

/// 默认按键串（文档化默认表）。
pub const fn default_binding(action: KeyAction) -> &'static str {
    match action {
        KeyAction::Palette => "ctrl+p",
        KeyAction::Transcript => "ctrl+o",
        KeyAction::ToggleSidebar => "ctrl+b",
        KeyAction::ClearNotice => "ctrl+l",
        KeyAction::Search => "ctrl+f",
        KeyAction::Inbox => "ctrl+g",
        KeyAction::Settings => "f2",
        KeyAction::ThemePicker => "ctrl+t",
        KeyAction::Checkpoints => "alt+r",
        KeyAction::HistorySearch => "ctrl+r",
        KeyAction::Editor => "alt+e",
        KeyAction::Stash => "alt+s",
    }
}

/// 单个按键绑定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyBinding {
    /// 键码。
    pub code: KeyCode,
    /// 修饰键。
    pub modifiers: KeyModifiers,
}

impl KeyBinding {
    /// 判断按键事件是否匹配（忽略 `KeyEventKind` 与重复标记）。
    pub fn matches(&self, key: &KeyEvent) -> bool {
        if key.code != self.code {
            return false;
        }
        // 大写字母自带 SHIFT；解析时统一按小写存储并允许 SHIFT 位参与比较。
        let pressed = normalized_modifiers(key.modifiers, &key.code);
        pressed == normalized_modifiers(self.modifiers, &self.code)
    }
}

fn normalized_modifiers(modifiers: KeyModifiers, code: &KeyCode) -> KeyModifiers {
    let mut result = modifiers;
    if let KeyCode::Char(character) = code
        && character.is_ascii_uppercase()
    {
        result.remove(KeyModifiers::SHIFT);
    }
    result
}

/// 解析按键串（如 `ctrl+p`、`alt+enter`、`f2`、`shift+tab`）。
pub fn parse_binding(raw: &str) -> Option<KeyBinding> {
    let mut modifiers = KeyModifiers::empty();
    let mut key_part: Option<&str> = None;
    for token in raw
        .split('+')
        .map(str::trim)
        .filter(|token| !token.is_empty())
    {
        match token.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => modifiers.insert(KeyModifiers::CONTROL),
            "alt" => modifiers.insert(KeyModifiers::ALT),
            "shift" => modifiers.insert(KeyModifiers::SHIFT),
            _ => {
                if key_part.is_some() {
                    return None;
                }
                key_part = Some(token);
            }
        }
    }
    let code = parse_key_code(key_part?)?;
    Some(KeyBinding { code, modifiers })
}

fn parse_key_code(token: &str) -> Option<KeyCode> {
    let lower = token.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix('f')
        && let Ok(index) = rest.parse::<u8>()
        && (1..=12).contains(&index)
    {
        return Some(KeyCode::F(index));
    }
    let code = match lower.as_str() {
        "enter" | "return" => KeyCode::Enter,
        "esc" | "escape" => KeyCode::Esc,
        "tab" => KeyCode::Tab,
        "backtab" => KeyCode::BackTab,
        "backspace" => KeyCode::Backspace,
        "delete" | "del" => KeyCode::Delete,
        "up" => KeyCode::Up,
        "down" => KeyCode::Down,
        "left" => KeyCode::Left,
        "right" => KeyCode::Right,
        "home" => KeyCode::Home,
        "end" => KeyCode::End,
        "pageup" => KeyCode::PageUp,
        "pagedown" => KeyCode::PageDown,
        "space" => KeyCode::Char(' '),
        other if other.chars().count() == 1 => KeyCode::Char(other.chars().next()?),
        _ => return None,
    };
    Some(code)
}

/// 已解析的动作键位表。
#[derive(Debug, Clone)]
pub struct Keymap {
    bindings: Vec<(KeyAction, KeyBinding)>,
}

impl Default for Keymap {
    fn default() -> Self {
        Self::from_overrides(&BTreeMap::new())
    }
}

impl Keymap {
    /// 由本地设置覆盖表构建；未知动作名与非法按键串被忽略。
    pub fn from_overrides(overrides: &BTreeMap<String, String>) -> Self {
        let mut bindings = Vec::with_capacity(KeyAction::ALL.len());
        for action in KeyAction::ALL {
            let raw = overrides
                .get(action.name())
                .map(String::as_str)
                .unwrap_or_else(|| default_binding(action));
            let binding = parse_binding(raw)
                .or_else(|| parse_binding(default_binding(action)))
                .unwrap_or(KeyBinding {
                    code: KeyCode::Null,
                    modifiers: KeyModifiers::NONE,
                });
            bindings.push((action, binding));
        }
        Self { bindings }
    }

    /// 查找按键对应的动作。
    pub fn action_for(&self, key: &KeyEvent) -> Option<KeyAction> {
        self.bindings
            .iter()
            .find(|(_, binding)| binding.matches(key))
            .map(|(action, _)| *action)
    }

    /// 返回动作当前绑定的按键（用于帮助展示与设置页）。
    pub fn binding_of(&self, action: KeyAction) -> Option<KeyBinding> {
        self.bindings
            .iter()
            .find(|(candidate, _)| *candidate == action)
            .map(|(_, binding)| *binding)
    }
}

/// 把按键绑定还原为可编辑字符串（如 `ctrl+p`、`f2`）。
pub fn binding_to_string(binding: KeyBinding) -> String {
    let mut parts: Vec<String> = Vec::new();
    if binding.modifiers.contains(KeyModifiers::CONTROL) {
        parts.push("ctrl".to_owned());
    }
    if binding.modifiers.contains(KeyModifiers::ALT) {
        parts.push("alt".to_owned());
    }
    if binding.modifiers.contains(KeyModifiers::SHIFT) {
        parts.push("shift".to_owned());
    }
    let key = match binding.code {
        KeyCode::F(index) => format!("f{index}"),
        KeyCode::Char(character) => character.to_string(),
        KeyCode::Enter => "enter".to_owned(),
        KeyCode::Esc => "esc".to_owned(),
        KeyCode::Tab => "tab".to_owned(),
        KeyCode::BackTab => "backtab".to_owned(),
        KeyCode::Backspace => "backspace".to_owned(),
        KeyCode::Delete => "delete".to_owned(),
        KeyCode::Up => "up".to_owned(),
        KeyCode::Down => "down".to_owned(),
        KeyCode::Left => "left".to_owned(),
        KeyCode::Right => "right".to_owned(),
        KeyCode::Home => "home".to_owned(),
        KeyCode::End => "end".to_owned(),
        KeyCode::PageUp => "pageup".to_owned(),
        KeyCode::PageDown => "pagedown".to_owned(),
        _ => return String::new(),
    };
    parts.push(key);
    parts.join("+")
}
