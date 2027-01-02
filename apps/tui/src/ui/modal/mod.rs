//! 模态浮层渲染：按职责拆分的浮层实现与统一分发入口。
//!
//! 本模块只做装配：`draw` 由 `dispatch` 提供，几何与样式原语由 `popup` 提供，
//! 具体浮层渲染位于各自的领域子模块。

mod backtrack;
mod catalog;
mod confirm;
mod context;
mod dialog;
mod diff;
mod dispatch;
mod health;
mod hooks;
mod image;
mod panel;
mod picker;
mod popup;
mod question;
mod setting;
mod shell;
mod side_question;
mod statusline;
mod terminal;
mod timeline;
mod usage;

pub use dispatch::draw;
