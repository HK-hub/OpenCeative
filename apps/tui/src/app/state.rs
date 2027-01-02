//! TUI 应用状态（单一所有者，纯数据结构）。

use oc_client::{ConnectionPhase, SessionProjection};
use oc_protocol::{
    AgentProfileDescriptor, CheckpointSummary, ConfigDefinitionDto, InboxItem, InboxPause,
    ModeCapabilityPack, ModelDescriptorDto, Project, RuntimeCostResult, Session, SkillDescriptor,
    WorkspaceFileMatch,
};
use ratatui_image::picker::Picker;

use super::catalog::CatalogData;
use super::image_preview::ImagePreviewState;
use super::keymap::Keymap;
use super::panels::PanelsData;
use super::permission_mode::PermissionMode;
use super::settings::{LocalSettings, MAX_OPEN_TABS};
use super::shell::PendingShell;
use super::terminal::TerminalState;
use super::vim::VimState;
use crate::i18n::{Locale, LocalizedText};
use crate::theme::ThemeMode;

pub use super::composer::{CompletionItem, CompletionKind, CompletionState, ComposerState};
pub use super::modal::{
    CatalogKind, ContextView, DeleteConfirm, DiffView, HookEntry, HooksView, Overlay, PanelKind,
    PromptPurpose, PromptState, QuestionFocus, QuestionForm, SearchMatch, SettingsTab,
};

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
    /// Inbox 自动推进暂停状态。
    pub inbox_paused: Option<InboxPause>,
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
            inbox_paused: None,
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
    /// 本地偏好（持久化到 settings.json）。
    pub settings: LocalSettings,
    /// 生效键位表。
    pub keymap: Keymap,
    /// vim 输入状态。
    pub vim: VimState,
    /// 面板数据缓存（Todo/Task/Goal/Cron/Background）。
    pub panels: PanelsData,
    /// 目录数据缓存（提示词/记忆/触发/MCP/工具）。
    pub catalog: CatalogData,
    /// 终端面板状态。
    pub terminal: TerminalState,
    /// 检查点列表（`/rewind` 面板）。
    pub checkpoints: Vec<CheckpointSummary>,
    /// 权限规则数组（`/rules` 面板）。
    pub permission_rules: Vec<serde_json::Value>,
    /// 配置定义列表（设置页 Core 标签）。
    pub config_definitions: Vec<ConfigDefinitionDto>,
    /// 正在编辑的 Inbox 项标识（提交输入框时走 `inbox.edit`）。
    pub inbox_edit: Option<String>,
    /// 连接状态。
    pub connection: ConnectionStatus,
    /// 连接状态补充信息。
    pub connection_message: Option<String>,
    /// 项目列表。
    pub projects: Vec<Project>,
    /// 会话列表。
    pub sessions: Vec<Session>,
    /// 已归档会话标识列表（来自 `session.list`）。
    pub archived_sessions: Vec<String>,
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
    /// 搜索跳转目标（转录行号，来自顶部）。
    pub transcript_jump: Option<usize>,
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
    /// 动画帧计数（减少动画时保持 0）。
    pub animation_frame: u64,
    /// 分叉后是否自动打开检查点面板（回溯「分叉并回退文件」）。
    pub pending_rewind: bool,
    /// 启动时通过 `--add-dir` 传入的目录（规范化绝对路径）。
    pub cli_add_dirs: Vec<String>,
    /// 当前会话/新会话生效的附加授权目录。
    pub additional_dirs: Vec<String>,
    /// 当前会话是否待合并启动参数中的附加目录（取得 controller 后写回 Core）。
    pub pending_cli_merge: bool,
    /// 正在运行的用户 Shell（`!` 模式）。
    pub active_shell: Option<PendingShell>,
    /// 终端图形能力与单元格尺寸探测结果。
    pub picker: Picker,
    /// 当前打开的图片预览状态。
    pub image_preview: Option<ImagePreviewState>,
    /// 是否使用内联 scrollback 视口。
    pub inline_mode: bool,
    /// 已写入终端 scrollback 的转录条目数。
    pub inline_committed_items: usize,
    /// 打开的会话标签页（会话标识，按打开顺序）。
    pub tabs: Vec<String>,
    /// 草稿自动保存的 tick 计数器（节流）。
    pub draft_tick: u8,
}

impl AppState {
    /// 创建初始状态。
    pub fn new(locale: Locale, theme: ThemeMode, client_id: String) -> Self {
        let mut settings = LocalSettings::default();
        settings.set_theme(theme);
        settings.set_locale(locale);
        Self::with_settings(locale, theme, client_id, settings)
    }

    /// 以已加载的本地设置创建初始状态。
    pub fn with_settings(
        locale: Locale,
        theme: ThemeMode,
        client_id: String,
        mut settings: LocalSettings,
    ) -> Self {
        settings.set_theme(theme);
        settings.set_locale(locale);
        let keymap = Keymap::from_overrides(&settings.keymap);
        let tabs = settings.open_tabs.clone();
        Self {
            locale,
            theme,
            client_id,
            settings,
            keymap,
            vim: VimState::default(),
            panels: PanelsData::default(),
            catalog: CatalogData::default(),
            terminal: TerminalState::default(),
            checkpoints: Vec::new(),
            permission_rules: Vec::new(),
            config_definitions: Vec::new(),
            inbox_edit: None,
            connection: ConnectionStatus::Starting,
            connection_message: None,
            projects: Vec::new(),
            sessions: Vec::new(),
            archived_sessions: Vec::new(),
            active: None,
            overlay: None,
            composer: ComposerState::default(),
            notice: None,
            should_quit: false,
            clear_transcript: false,
            transcript_scroll: 0,
            transcript_jump: None,
            sidebar_collapsed: false,
            quit_pending: false,
            file_search: FileSearchCache::default(),
            bootstrapped: false,
            auto_session_attempted: false,
            animation_frame: 0,
            pending_rewind: false,
            cli_add_dirs: Vec::new(),
            additional_dirs: Vec::new(),
            pending_cli_merge: false,
            active_shell: None,
            picker: Picker::halfblocks(),
            image_preview: None,
            inline_mode: false,
            inline_committed_items: 0,
            tabs,
            draft_tick: 0,
        }
    }

    /// 确保会话出现在标签页，并在超限时淘汰非当前标签；返回是否变化。
    pub fn ensure_tab(&mut self, session_id: &str) -> bool {
        if self.tabs.iter().any(|id| id == session_id) {
            return false;
        }
        self.tabs.push(session_id.to_owned());
        while self.tabs.len() > MAX_OPEN_TABS {
            let Some(position) = self
                .tabs
                .iter()
                .position(|existing| existing.as_str() != session_id)
            else {
                break;
            };
            self.tabs.remove(position);
        }
        self.settings.open_tabs = self.tabs.clone();
        true
    }

    /// 移除标签页并同步本地设置；返回是否变化。
    pub fn remove_tab(&mut self, session_id: &str) -> bool {
        let before = self.tabs.len();
        self.tabs.retain(|id| id != session_id);
        if self.tabs.len() == before {
            return false;
        }
        self.settings.open_tabs = self.tabs.clone();
        true
    }

    /// 仅保留仍存在的会话标签页并同步设置；返回是否变化。
    pub fn reconcile_tabs(&mut self, sessions: &[Session]) -> bool {
        let before = self.tabs.clone();
        self.tabs
            .retain(|id| sessions.iter().any(|session| &session.id == id));
        if self.tabs == before {
            return false;
        }
        self.settings.open_tabs = self.tabs.clone();
        true
    }

    /// 计算新会话应携带的附加目录：当前列表 + 启动参数，去重并保序。
    pub fn desired_additional_dirs(&self) -> Vec<String> {
        let mut dirs = self.additional_dirs.clone();
        for dir in &self.cli_add_dirs {
            if !dirs.contains(dir) {
                dirs.push(dir.clone());
            }
        }
        dirs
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

    /// 同步偏好变更到生效字段并返回需要持久化的设置。
    pub fn apply_theme(&mut self, theme: ThemeMode) {
        self.theme = theme;
        self.settings.set_theme(theme);
    }

    /// 同步语言并写入偏好。
    pub fn apply_locale(&mut self, locale: Locale) {
        self.locale = locale;
        self.settings.set_locale(locale);
    }

    /// 以本地设置重建键位表。
    pub fn rebuild_keymap(&mut self) {
        self.keymap = Keymap::from_overrides(&self.settings.keymap);
    }
}
