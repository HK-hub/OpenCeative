//! 派生设置提供者：在基础提供者快照上应用纯变换。
//!
//! 用于 Agent 提示词覆盖与子代理/teammate 预算收敛；派生视图不缓存结果，
//! 因此基础设置热更新会立即反映到后续 `snapshot()` 读取。

use std::sync::Arc;

use super::SettingsProvider;
use super::model::HarnessSettings;

type SettingsTransform = Arc<dyn Fn(&mut HarnessSettings) + Send + Sync>;

/// 以基础提供者为源、每次读取后应用纯变换的设置提供者。
pub struct TransformedSettings {
    base: Arc<dyn SettingsProvider>,
    transform: SettingsTransform,
}

impl TransformedSettings {
    /// 使用基础提供者与纯变换创建派生视图。
    pub fn new<F>(base: Arc<dyn SettingsProvider>, transform: F) -> Self
    where
        F: Fn(&mut HarnessSettings) + Send + Sync + 'static,
    {
        Self {
            base,
            transform: Arc::new(transform),
        }
    }
}

impl SettingsProvider for TransformedSettings {
    fn snapshot(&self) -> Arc<HarnessSettings> {
        let mut next = self.base.snapshot().as_ref().clone();
        (self.transform)(&mut next);
        Arc::new(next)
    }

    fn generation(&self) -> u64 {
        self.base.generation()
    }
}
