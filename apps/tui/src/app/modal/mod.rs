//! 模态浮层状态：枚举、表单、输入、面板类别与搜索结果。
//!
//! 与 `ui::modal` 对应：本模块只描述状态与不变量，渲染在 UI 层完成。

mod confirm;
mod context;
mod diff;
mod hooks;
mod panel;
mod prompt;
mod question;
mod search;
mod state;

pub use confirm::{DeleteConfirm, StopConfirm};
pub use context::ContextView;
pub use diff::{DiffTab, DiffView};
pub use hooks::{HookEntry, HooksView};
pub use panel::{CatalogKind, PanelKind, SettingsTab};
pub use prompt::{PromptPurpose, PromptState};
pub use question::{QuestionFocus, QuestionForm};
pub use search::SearchMatch;
pub use state::Overlay;
