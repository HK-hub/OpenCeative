//! Provider 弹性 key 与维度定义。
//!
//! 凭据维度只使用凭据引用或环境变量名标签，禁止把明文密钥拼入 key。

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::harness::provider::ProviderProtocol;

const GLOBAL_KEY: &str = "global";
const PROVIDER_KEY_PREFIX: &str = "provider:";
const MODEL_KEY_PREFIX: &str = "model:";
const CREDENTIAL_KEY_PREFIX: &str = "credential:";

/// Provider 身份信息；用于派生限流/熔断 key，不包含密钥明文。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderIdentity {
    /// 协议适配器类型。
    pub protocol: ProviderProtocol,
    /// 凭据引用标签，例如 `credential:keyring/openai` 或 `env:OPENAI_API_KEY`。
    pub credential_id: String,
}

impl ProviderIdentity {
    /// 创建 Provider 身份。
    pub fn new(protocol: ProviderProtocol, credential_id: impl Into<String>) -> Self {
        Self {
            protocol,
            credential_id: credential_id.into(),
        }
    }
}

/// 限流维度。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RateLimitDimension {
    /// 全部模型调用共享的全局桶。
    Global,
    /// 按协议类型隔离的桶。
    Provider,
    /// 按请求模型隔离的桶。
    Model,
    /// 按凭据引用/环境标签隔离的桶。
    Credential,
}

impl RateLimitDimension {
    /// 返回稳定配置字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Global => "global",
            Self::Provider => "provider",
            Self::Model => "model",
            Self::Credential => "credential",
        }
    }

    /// 从配置字符串解析维度。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "global" => Some(Self::Global),
            "provider" => Some(Self::Provider),
            "model" => Some(Self::Model),
            "credential" => Some(Self::Credential),
            _ => None,
        }
    }
}

impl fmt::Display for RateLimitDimension {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// 限流桶 key；同一次调用每个启用维度对应一个 key。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RateLimitKey(String);

impl RateLimitKey {
    /// 使用稳定字符串创建 key。
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// 返回 key 字符串。
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RateLimitKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// 熔断状态 key；按 Provider 与模型隔离。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CircuitKey(String);

impl CircuitKey {
    /// 按 Provider 身份与请求模型派生熔断 key。
    pub fn for_model(identity: &ProviderIdentity, model: &str) -> Self {
        Self(format!(
            "{PROVIDER_KEY_PREFIX}{}:{MODEL_KEY_PREFIX}{model}",
            identity.protocol.as_str()
        ))
    }

    /// 返回 key 字符串。
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for CircuitKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// 按启用维度与调用上下文派生限流 key 列表。
pub fn rate_limit_keys(
    dimensions: &[RateLimitDimension],
    identity: &ProviderIdentity,
    model: &str,
) -> Vec<RateLimitKey> {
    dimensions
        .iter()
        .map(|dimension| match dimension {
            RateLimitDimension::Global => RateLimitKey::new(GLOBAL_KEY),
            RateLimitDimension::Provider => RateLimitKey::new(format!(
                "{PROVIDER_KEY_PREFIX}{}",
                identity.protocol.as_str()
            )),
            RateLimitDimension::Model => RateLimitKey::new(format!("{MODEL_KEY_PREFIX}{model}")),
            RateLimitDimension::Credential => {
                RateLimitKey::new(format!("{CREDENTIAL_KEY_PREFIX}{}", identity.credential_id))
            }
        })
        .collect()
}
