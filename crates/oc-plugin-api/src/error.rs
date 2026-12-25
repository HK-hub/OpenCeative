//! 插件注册表构建错误。

use crate::HookStage;

/// 插件注册表构建失败的原因。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PluginError {
    /// 插件 ID 重复。
    #[error("插件 ID 重复：{0}")]
    DuplicatePlugin(String),
    /// 模式能力包 ID 重复。
    #[error("能力包 ID 重复：{0}")]
    DuplicateCapabilityPack(String),
    /// 同一阶段内钩子名称重复。
    #[error("阶段 {stage:?} 中钩子重复：{name}")]
    DuplicateHook {
        /// 发生重复的阶段。
        stage: HookStage,
        /// 重复的钩子名称。
        name: String,
    },
    /// 钩子依赖了不存在的同阶段钩子。
    #[error("阶段 {stage:?} 中钩子 {hook} 依赖缺失的钩子 {missing}")]
    MissingDependency {
        /// 钩子所属阶段。
        stage: HookStage,
        /// 声明依赖的钩子。
        hook: String,
        /// 缺失的依赖名称。
        missing: String,
    },
    /// 同阶段钩子依赖存在环。
    #[error("阶段 {stage:?} 存在钩子依赖环：{hooks:?}")]
    CyclicDependency {
        /// 存在环的阶段。
        stage: HookStage,
        /// 处于环中或无法排序的钩子。
        hooks: Vec<String>,
    },
}
