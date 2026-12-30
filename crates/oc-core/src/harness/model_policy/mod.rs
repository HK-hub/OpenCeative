//! 模型选择来源与执行策略：显式锁定或继承父循环当前生效模型。

use std::fmt;

/// 模型标识最大字符数。
pub const MAX_MODEL_POLICY_CHARS: usize = 256;

/// 模型选择来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelSelectionSource {
    /// 工具 spawn 参数显式指定。
    Request,
    /// 子代理画像配置显式指定。
    Profile,
    /// 未配置模型，继承父会话当前生效模型。
    InheritedParent,
}

impl ModelSelectionSource {
    /// 事件与审计使用的稳定字符串。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Request => "request",
            Self::Profile => "profile",
            Self::InheritedParent => "inherited_parent",
        }
    }
}

impl fmt::Display for ModelSelectionSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// 一次 Loop/子代理执行的模型策略。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelExecutionPolicy {
    /// 生效模型标识。
    pub model: String,
    /// 模型选择来源。
    pub source: ModelSelectionSource,
    /// 继承路径上的父模型标识；显式路径可为空。
    pub parent_model: Option<String>,
    /// false 时恢复策略禁止产生 `SwitchModel`。
    pub allow_model_fallback: bool,
    /// false 时循环忽略 Skill 的模型覆盖。
    pub allow_skill_model_override: bool,
}

impl ModelExecutionPolicy {
    /// 构造显式锁定策略：禁止模型 fallback 与 Skill 模型覆盖。
    pub fn explicit(
        model: impl Into<String>,
        source: ModelSelectionSource,
    ) -> Result<Self, String> {
        let model = validate_model(model.into())?;
        Ok(Self {
            model,
            source,
            parent_model: None,
            allow_model_fallback: false,
            allow_skill_model_override: false,
        })
    }

    /// 构造继承策略；保留父策略的锁定标记。
    pub fn inherited(
        model: impl Into<String>,
        parent_model: Option<String>,
        allow_model_fallback: bool,
        allow_skill_model_override: bool,
    ) -> Result<Self, String> {
        let model = validate_model(model.into())?;
        Ok(Self {
            model,
            source: ModelSelectionSource::InheritedParent,
            parent_model,
            allow_model_fallback,
            allow_skill_model_override,
        })
    }

    /// 普通主循环当前模型快照。
    pub fn current(model: impl Into<String>) -> Result<Self, String> {
        Self::inherited(model, None, true, true)
    }

    /// 返回更新了 `model` 的策略副本（保留来源与锁定标记）。
    pub fn with_model(&self, model: impl Into<String>) -> Result<Self, String> {
        let model = validate_model(model.into())?;
        Ok(Self {
            model,
            ..self.clone()
        })
    }
}

/// 校验模型标识：非空、无控制字符、长度受限且无首尾空白。
pub fn validate_model(model: String) -> Result<String, String> {
    let trimmed = model.trim();
    if trimmed.is_empty()
        || trimmed != model
        || trimmed.chars().count() > MAX_MODEL_POLICY_CHARS
        || trimmed.chars().any(char::is_control)
    {
        return Err(format!(
            "模型标识必须为 1..={MAX_MODEL_POLICY_CHARS} 个不含控制字符且无首尾空白的字符"
        ));
    }
    Ok(trimmed.to_owned())
}
