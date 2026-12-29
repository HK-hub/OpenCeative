//! 运行时配置解析子模块：入口管线、Harness 基础设置与 Web 搜索设置。
//!
//! - `pipeline`：对外入口 `RuntimeConfig::resolve`、设置汇总与 Provider/MCP 解析；
//! - `base_settings`：HarnessSettings 通用字段与各功能子配置的逐项解析；
//! - `web_search`：Web 抓取与多 Provider 搜索配置解析。

mod base_settings;
mod pipeline;
mod web_search;
