//! TUI 应用状态（单一所有者，纯数据结构）。

use oc_client::{ConnectionPhase, SessionProjection};
use oc_protocol::{
    AgentProfileDescriptor, InboxItem, ModeCapabilityPack, ModelDescriptorDto, Project,
    RuntimeCostResult, Session, SkillDescriptor, WorkspaceFileMatch,
};

use super::permission_mode::PermissionMode;
use crate::i18n::{Locale, LocalizedText};
use crate::theme::ThemeMode;

pub use super::overlay_state::{Overlay, QuestionFocus, QuestionForm};

/// 当前连接状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConnectionStatus {
    /// 尚未连接。
    #[default]
    Starting,
    /// 已连接。
    Connected,
    /// 连接断开，正在重连。
    Reconnecting,
    /// 连接失败。
    Failed,
}

/// 补全类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionKind {
    /// `/` 命令补全。
    Command,
    /// `@` 文件补全。
    File,
    /// `$` 技能补全。
    Skill,
}

/// 单个补全项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionItem {
    /// 展示标签。
    pub label: String,
    /// 次级说明。
    pub detail: String,
    /// 接受补全时插入的文本。
    pub insert: String,
}

/// 补全弹层状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionState {
    /// 补全类型。
    pub kind: CompletionKind,
    /// 触发字符在输入中的字符下标。
    pub trigger_index: usize,
    /// 候选项。
    pub items: Vec<CompletionItem>,
    /// 当前选中项。
    pub selected: usize,
    /// 是否正在加载（文件搜索）。
    pub loading: bool,
}

/// 输入框状态（字符级光标，CJK 安全）。
#[derive(Debug, Clone, Default)]
pub struct ComposerState {
    /// 当前文本。
    pub text: String,
    /// 光标字符下标（0..=字符数）。
    pub cursor: usize,
    /// 已发送历史。
    pub history: Vec<String>,
    /// 当前历史浏览位置。
    pub history_index: Option<usize>,
    /// 浏览历史前的草稿。
    pub history_draft: String,
    /// 补全弹层。
    pub completion: Option<CompletionState>,
}

impl ComposerState {
    /// 设置文本并把光标放到末尾。
    pub fn set_text(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.cursor = self.text.chars().count();
        self.completion = None;
    }

    /// 清空输入与历史浏览状态（保留输入历史）。
    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.history_index = None;
        self.history_draft.clear();
        self.completion = None;
    }

    /// 在光标处插入文本。
    pub fn insert_str(&mut self, value: &str) {
        let byte = char_to_byte(&self.text, self.cursor);
        self.text.insert_str(byte, value);
        self.cursor += value.chars().count();
    }

    /// 在光标处插入换行。
    pub fn insert_newline(&mut self) {
        self.insert_str("\n");
    }

    /// 删除光标前一个字符。
    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let end = char_to_byte(&self.text, self.cursor);
        let start = char_to_byte(&self.text, self.cursor - 1);
        self.text.replace_range(start..end, "");
        self.cursor -= 1;
    }

    /// 删除光标处字符。
    pub fn delete(&mut self) {
        let count = self.text.chars().count();
        if self.cursor >= count {
            return;
        }
        let start = char_to_byte(&self.text, self.cursor);
        let end = char_to_byte(&self.text, self.cursor + 1);
        self.text.replace_range(start..end, "");
    }

    /// 光标左移。
    pub fn move_left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    /// 光标右移。
    pub fn move_right(&mut self) {
        let count = self.text.chars().count();
        if self.cursor < count {
            self.cursor += 1;
        }
    }

    /// 光标移到行首/全文开头。
    pub fn move_home(&mut self) {
        self.cursor = 0;
    }

    /// 光标移到全文末尾。
    pub fn move_end(&mut self) {
        self.cursor = self.text.chars().count();
    }

    /// 光标所在行首/行尾。
    pub fn move_line_start(&mut self) {
        let chars: Vec<char> = self.text.chars().collect();
        let mut index = self.cursor.min(chars.len());
        while index > 0 && chars[index - 1] != '\n' {
            index -= 1;
        }
        self.cursor = index;
    }

    /// 光标移到当前行尾。
    pub fn move_line_end(&mut self) {
        let chars: Vec<char> = self.text.chars().collect();
        let mut index = self.cursor.min(chars.len());
        while index < chars.len() && chars[index] != '\n' {
            index += 1;
        }
        self.cursor = index;
    }

    /// 取出当前文本并清空（用于提交）。
    pub fn take(&mut self) -> String {
        let value = std::mem::take(&mut self.text);
        let trimmed = value.trim().to_owned();
        if !trimmed.is_empty() {
            self.history.push(trimmed.clone());
        }
        self.cursor = 0;
        self.history_index = None;
        self.history_draft.clear();
        self.completion = None;
        trimmed
    }
}

fn char_to_byte(text: &str, char_index: usize) -> usize {
    text.char_indices()
        .nth(char_index)
        .map(|(index, _)| index)
        .unwrap_or(text.len())
}

/// 活动会话视图状态。
#[derive(Debug, Clone)]
pub struct ActiveSession {
    /// 会话元数据。
    pub session: Session,
    /// 共享事件投影。
    pub projection: SessionProjection,
    /// controller epoch；只读或未取得时为 None。
    pub lease_epoch: Option<u64>,
    /// 是否只读查看。
    pub read_only: bool,
    /// 模型目录。
    pub models: Vec<ModelDescriptorDto>,
    /// 模式列表。
    pub modes: Vec<ModeCapabilityPack>,
    /// Agent 列表。
    pub agents: Vec<AgentProfileDescriptor>,
    /// 技能列表。
    pub skills: Vec<SkillDescriptor>,
    /// 当前权限模式。
    pub permission_mode: String,
    /// 当前会话模型标识（为空表示沿用 Core 默认）。
    pub model: String,
    /// 账单汇总。
    pub cost: Option<RuntimeCostResult>,
    /// 待处理 Inbox 队列（展示用）。
    pub inbox: Vec<InboxItem>,
}

impl ActiveSession {
    /// 创建活动会话视图。
    pub fn new(session: Session) -> Self {
        Self {
            session,
            projection: SessionProjection::new(),
            lease_epoch: None,
            read_only: false,
            models: Vec::new(),
            modes: Vec::new(),
            agents: Vec::new(),
            skills: Vec::new(),
            permission_mode: PermissionMode::Default.as_str().to_owned(),
            model: String::new(),
            cost: None,
            inbox: Vec::new(),
        }
    }

    /// 当前有效 epoch（只读或未取得时为 None）。
    pub fn lease_epoch(&self) -> Option<u64> {
        if self.read_only {
            None
        } else {
            self.lease_epoch
        }
    }

    /// 同步会话元数据到投影。
    pub fn sync_session(&mut self, session: Session) {
        self.projection.session = Some(session.clone());
        self.session = session;
    }

    /// 是否正在运行 turn。
    pub fn is_busy(&self) -> bool {
        self.projection.is_turn_active()
    }
}

/// 最近一次文件搜索结果缓存（用于补全过滤）。
#[derive(Debug, Clone, Default)]
pub struct FileSearchCache {
    /// 最近查询串。
    pub query: String,
    /// 命中文件。
    pub files: Vec<WorkspaceFileMatch>,
}

/// TUI 应用状态。
pub struct AppState {
    /// 语言。
    pub locale: Locale,
    /// 主题。
    pub theme: ThemeMode,
    /// 客户端标识。
    pub client_id: String,
    /// 连接状态。
    pub connection: ConnectionStatus,
    /// 连接状态补充信息。
    pub connection_message: Option<String>,
    /// 项目列表。
    pub projects: Vec<Project>,
    /// 会话列表。
    pub sessions: Vec<Session>,
    /// 活动会话。
    pub active: Option<ActiveSession>,
    /// 当前浮层。
    pub overlay: Option<Overlay>,
    /// 输入框。
    pub composer: ComposerState,
    /// 轻量状态提示。
    pub notice: Option<LocalizedText>,
    /// 是否退出。
    pub should_quit: bool,
    /// 是否清空当前转录视图。
    pub clear_transcript: bool,
    /// 转录滚动偏移（0 表示贴底）。
    pub transcript_scroll: usize,
    /// 侧栏是否折叠。
    pub sidebar_collapsed: bool,
    /// 是否等待二次 Ctrl+C 确认退出。
    pub quit_pending: bool,
    /// 最近文件搜索缓存。
    pub file_search: FileSearchCache,
    /// 启动恢复完成标志。
    pub bootstrapped: bool,
    /// 是否已尝试自动创建首个会话。
    pub auto_session_attempted: bool,
}

impl AppState {
    /// 创建初始状态。
    pub fn new(locale: Locale, theme: ThemeMode, client_id: String) -> Self {
        Self {
            locale,
            theme,
            client_id,
            connection: ConnectionStatus::Starting,
            connection_message: None,
            projects: Vec::new(),
            sessions: Vec::new(),
            active: None,
            overlay: None,
            composer: ComposerState::default(),
            notice: None,
            should_quit: false,
            clear_transcript: false,
            transcript_scroll: 0,
            sidebar_collapsed: false,
            quit_pending: false,
            file_search: FileSearchCache::default(),
            bootstrapped: false,
            auto_session_attempted: false,
        }
    }

    /// 更新连接阶段到活动投影。
    pub fn sync_connection_phase(&mut self) {
        if let Some(active) = self.active.as_mut() {
            let phase = match self.connection {
                ConnectionStatus::Connected => ConnectionPhase::Connected,
                ConnectionStatus::Starting | ConnectionStatus::Reconnecting => {
                    ConnectionPhase::Reconnecting
                }
                ConnectionStatus::Failed => ConnectionPhase::Reconnecting,
            };
            active.projection.set_connection(phase);
        }
    }

    /// 设置一条轻量提示（渲染时按当前 locale 解析）。
    pub fn set_notice(&mut self, notice: impl Into<LocalizedText>) {
        self.notice = Some(notice.into());
    }
}
