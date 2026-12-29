//! 设置提供者端口：所有需要读取运行期设置的组件都依赖此抽象。
//!
//! 生产环境由 `LiveSettings` 提供可热替换的原子快照；固定配置与测试可直接
//! 使用 `HarnessSettings` 自身的静态实现；派生视图由 `TransformedSettings`
//! 在每次读取基础提供者后应用纯变换，保证基础配置更新对派生组件可见。

use std::sync::Arc;

use super::model::HarnessSettings;

/// 运行期设置提供者端口。
pub trait SettingsProvider: Send + Sync {
    /// 返回当前有效的不可变设置快照。
    ///
    /// 调用方应在一次 turn 或一次工具调用内复用同一份快照，避免跨调用撕裂。
    fn snapshot(&self) -> Arc<HarnessSettings>;
    /// 返回设置代际号；静态快照恒为 `0`，热更新存储每次成功替换递增。
    fn generation(&self) -> u64;
}

impl SettingsProvider for HarnessSettings {
    fn snapshot(&self) -> Arc<HarnessSettings> {
        Arc::new(self.clone())
    }

    fn generation(&self) -> u64 {
        0
    }
}
