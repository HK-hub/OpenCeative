//! 运行时配置解析子模块：入口管线、Harness 基础设置与 Web 搜索设置。
//!
//! - `pipeline`：对外入口 `RuntimeConfig::resolve`、设置汇总与 Provider/MCP 解析；
//! - `base_settings`：HarnessSettings 通用字段与各功能子配置的逐项解析；
//! - `prompt_settings`：五模式身份/装配模板与用户提问配置解析；
//! - `web_search`：Web 抓取与多 Provider 搜索配置解析。

mod base_settings;
mod extensions;
mod pipeline;
mod prompt_input;
mod prompt_settings;
mod session_settings;
mod telemetry_settings;
mod tooling_settings;
mod web_search;
