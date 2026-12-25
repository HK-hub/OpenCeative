//! 版本化配置种子：v3/v4/v5/v6 初始配置定义与批量写入器。

mod config;
mod v3;
mod v4;
mod v5;
mod v6;

pub(crate) use config::seed_configs;
pub(crate) use v3::v3_seeds;
pub(crate) use v4::v4_seeds;
pub(crate) use v5::v5_seeds;
pub(crate) use v6::v6_seeds;
