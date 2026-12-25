//! 版本化配置种子：v3/v4 初始配置定义与批量写入器。

mod config;
mod v3;
mod v4;

pub(crate) use config::seed_configs;
pub(crate) use v3::v3_seeds;
pub(crate) use v4::v4_seeds;
