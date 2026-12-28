//! Cassette 值对象与版本校验。

use serde::{Deserialize, Serialize};

use crate::harness::provider::{ChatRequest, ProviderErrorKind, ProviderEvent};

use super::error::CassetteError;

/// 当前 Cassette 格式版本；v2 包含 Prompt Cache 计划与缓存 token。
pub const CASSETTE_VERSION: u32 = 2;

/// 经过校验的 Cassette 标识，只允许文件安全字符。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CassetteId(String);

impl CassetteId {
    /// 校验并创建 Cassette 标识。
    pub fn new(value: impl Into<String>) -> Result<Self, CassetteError> {
        let value = value.into();
        let valid = !value.is_empty()
            && value.len() <= 128
            && value.chars().all(|character| {
                character.is_ascii_alphanumeric()
                    || character == '_'
                    || character == '-'
                    || character == '.'
            })
            && !value.contains("..");
        if !valid {
            return Err(CassetteError::InvalidId(value));
        }
        Ok(Self(value))
    }

    /// 返回标识字符串。
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for CassetteId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// 一次录制会话。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cassette {
    /// 格式版本；必须等于 [`CASSETTE_VERSION`]。
    pub version: u32,
    /// Cassette 标识。
    pub id: String,
    /// 按调用顺序保存的交互。
    pub interactions: Vec<CassetteInteraction>,
}

impl Cassette {
    /// 创建当前版本的空 Cassette。
    pub fn new(id: &CassetteId) -> Self {
        Self {
            version: CASSETTE_VERSION,
            id: id.as_str().to_owned(),
            interactions: Vec::new(),
        }
    }

    /// 校验版本与标识；不做旧格式兼容。
    pub fn validate(&self, expected: &CassetteId) -> Result<(), CassetteError> {
        if self.version != CASSETTE_VERSION {
            return Err(CassetteError::UnsupportedVersion {
                found: self.version,
                supported: CASSETTE_VERSION,
            });
        }
        if self.id != expected.as_str() {
            return Err(CassetteError::IdMismatch {
                expected: expected.as_str().to_owned(),
                actual: self.id.clone(),
            });
        }
        Ok(())
    }
}

/// 单次模型请求及其录制结果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CassetteInteraction {
    /// 规范化请求；不包含认证信息。
    pub request: ChatRequest,
    /// 录制结果。
    pub outcome: CassetteOutcome,
}

/// 录制结果：完整事件流或稳定错误分类。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum CassetteOutcome {
    /// 成功流事件；保留原始事件顺序。
    Events {
        /// Provider 事件流。
        events: Vec<ProviderEvent>,
    },
    /// 失败分类；不保存可能泄密的原始错误正文。
    Failure {
        /// 稳定错误分类。
        error_kind: ProviderErrorKind,
    },
}
