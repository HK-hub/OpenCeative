//! 配置存储、校验与解析端口。

use std::future::Future;
use std::pin::Pin;

use super::types::{ConfigDefinition, ConfigError, ConfigWrite, EffectiveScope, ResolvedConfig};

/// 配置存储端口。
pub type ConfigFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 配置值校验端口。
pub trait ConfigValidator: Send + Sync {
    /// 校验定义、写入作用域与值。
    fn validate(
        &self,
        definition: &ConfigDefinition,
        write: &ConfigWrite,
    ) -> Result<(), ConfigError>;
}

/// 配置解析端口。
pub trait ConfigResolver: Send + Sync {
    /// 按作用域优先级解析有效值。
    fn resolve(
        &self,
        config_key: &str,
        scope: &EffectiveScope,
    ) -> ConfigFuture<'_, Result<ResolvedConfig, ConfigError>>;
}
