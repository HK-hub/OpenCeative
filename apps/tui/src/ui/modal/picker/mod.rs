//! 列表类浮层：命令面板与会话 / 模型 / 模式 / Agent 选择器。
//!
//! 共用列表渲染在 `shared`，几何与边框原语来自 `super::popup`。

mod command;
mod history;
mod mode;
mod model;
mod session;
mod shared;

pub(crate) use command::draw_command_palette;
pub(crate) use history::draw_history_search;
pub(crate) use mode::draw_agent_picker;
pub(crate) use mode::draw_mode_picker;
pub(crate) use model::draw_model_picker;
pub(crate) use session::draw_session_picker;
