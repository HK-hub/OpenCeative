//! 配置中心测试共享常量与写入辅助。

use std::sync::Arc;

use oc_core::{
    ConfigScopeType, ConfigService, ConfigWrite, DefaultConfigValidator, KEY_EXECUTION_ENVIRONMENT,
    Repositories,
};
use serde_json::Value;

/// 执行环境配置键。
pub const SEED_EXECUTION_ENVIRONMENT: &str = KEY_EXECUTION_ENVIRONMENT;
/// OpenAI 凭据引用配置键。
pub const SEED_OPENAI_KEY: &str = "provider.openai.api_key";
/// 自动压缩开关配置键。
pub const SEED_AUTO_COMPACT: &str = "harness.auto_compact";
/// 上下文窗口配置键。
pub const SEED_CONTEXT_WINDOW: &str = "harness.context_window_tokens";
/// 命令超时配置键。
pub const SEED_COMMAND_TIMEOUT: &str = "tools.command_timeout_ms";
/// 测试操作者标识。
pub const TEST_ACTOR: &str = "test-cli";

/// 基于仓储集合构造使用默认校验器的配置服务。
pub fn service_for(repositories: &Repositories) -> ConfigService {
    ConfigService::new(
        repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    )
}

/// 构造无期望版本的配置写入请求。
pub fn write(key: &str, scope_type: ConfigScopeType, scope_id: &str, value: Value) -> ConfigWrite {
    ConfigWrite {
        config_key: key.to_owned(),
        scope_type,
        scope_id: scope_id.to_owned(),
        value,
        expected_version: None,
        actor: TEST_ACTOR.to_owned(),
        reason: None,
    }
}
