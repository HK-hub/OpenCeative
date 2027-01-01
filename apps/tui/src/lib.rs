//! OpenCreative TUI 客户端库：供二进制入口与测试复用的应用状态与界面渲染。

#![forbid(unsafe_code)]

pub mod app;
pub mod i18n;
pub mod theme;
pub mod ui;

pub use app::CliArgs;
