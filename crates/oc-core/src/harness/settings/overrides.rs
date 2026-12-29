//! 启动期设置覆盖：热重载解析后最后应用，保持高于配置中心的优先级。

use super::model::HarnessSettings;

/// 运行期覆盖集合；当前仅包含 CLI 覆盖的默认模型。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SettingsOverrides {
    default_model: Option<String>,
}

impl SettingsOverrides {
    /// 创建空覆盖集合。
    pub fn new() -> Self {
        Self::default()
    }

    /// 设置默认模型覆盖；空白字符串在应用后由 `HarnessSettings::validate` 拒绝。
    pub fn with_default_model(mut self, model: impl Into<String>) -> Self {
        self.default_model = Some(model.into());
        self
    }

    /// 将覆盖应用到设置；重载流程应在解析数据库配置后调用。
    pub fn apply(&self, settings: &mut HarnessSettings) {
        if let Some(model) = &self.default_model {
            settings.default_model = model.clone();
        }
    }

    /// 是否设置了默认模型覆盖。
    pub fn has_default_model(&self) -> bool {
        self.default_model.is_some()
    }
}
