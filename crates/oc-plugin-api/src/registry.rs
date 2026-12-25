//! 插件注册表构建器、不可变注册表与唯一性校验。

use std::collections::BTreeSet;

use oc_protocol::{ModeCapabilityPack, PluginDescriptor};

use crate::ordering::order_stage_hooks;
use crate::{HookSpec, HookStage, PluginError};

/// 编译期插件通过实现该 trait 贡献描述、能力包与钩子。
pub trait Plugin: Send + Sync {
    /// 返回插件身份与版本文档。
    fn descriptor(&self) -> PluginDescriptor;

    /// 向构建器注册能力包与钩子。
    fn register(&self, builder: &mut PluginRegistryBuilder) -> Result<(), PluginError>;
}

/// 插件注册表的临时构建器，最终通过 `build` 生成不可变注册表。
#[derive(Debug, Default)]
pub struct PluginRegistryBuilder {
    descriptors: Vec<PluginDescriptor>,
    capability_packs: Vec<ModeCapabilityPack>,
    hooks: Vec<HookSpec>,
}

impl PluginRegistryBuilder {
    /// 注册一个模式能力包；重复 ID 在 `build` 时拒绝。
    pub fn register_capability_pack(&mut self, pack: ModeCapabilityPack) {
        self.capability_packs.push(pack);
    }

    /// 注册一个阶段钩子；依赖校验与拓扑排序在 `build` 时完成。
    pub fn register_hook(&mut self, hook: HookSpec) {
        self.hooks.push(hook);
    }

    /// 校验唯一性、依赖与环，并生成按阶段拓扑排序的注册表。
    pub fn build(self) -> Result<PluginRegistry, PluginError> {
        validate_unique_descriptors(&self.descriptors)?;
        validate_unique_capability_packs(&self.capability_packs)?;
        let mut ordered_hooks = Vec::with_capacity(self.hooks.len());
        for stage in HookStage::ORDERED {
            let stage_hooks: Vec<HookSpec> = self
                .hooks
                .iter()
                .filter(|hook| hook.stage == stage)
                .cloned()
                .collect();
            ordered_hooks.extend(order_stage_hooks(stage, stage_hooks)?);
        }
        Ok(PluginRegistry {
            descriptors: self.descriptors,
            capability_packs: self.capability_packs,
            hooks: ordered_hooks,
        })
    }
}

/// 已校验、不可变的插件注册表。
#[derive(Debug, Clone)]
pub struct PluginRegistry {
    descriptors: Vec<PluginDescriptor>,
    capability_packs: Vec<ModeCapabilityPack>,
    hooks: Vec<HookSpec>,
}

impl PluginRegistry {
    /// 按传入顺序调用插件注册，并完成全局校验与钩子拓扑排序。
    pub fn build(plugins: &[&dyn Plugin]) -> Result<Self, PluginError> {
        let mut builder = PluginRegistryBuilder::default();
        for plugin in plugins {
            builder.descriptors.push(plugin.descriptor());
            plugin.register(&mut builder)?;
        }
        builder.build()
    }

    /// 返回所有已注册插件的描述，顺序与构建输入一致。
    pub fn descriptors(&self) -> &[PluginDescriptor] {
        &self.descriptors
    }

    /// 返回所有已注册的模式能力包。
    pub fn capability_packs(&self) -> &[ModeCapabilityPack] {
        &self.capability_packs
    }

    /// 返回指定阶段已按依赖关系排序的钩子。
    pub fn hooks_for(&self, stage: HookStage) -> Vec<&HookSpec> {
        self.hooks
            .iter()
            .filter(|hook| hook.stage == stage)
            .collect()
    }
}

fn validate_unique_descriptors(descriptors: &[PluginDescriptor]) -> Result<(), PluginError> {
    let mut ids = BTreeSet::new();
    for descriptor in descriptors {
        if !ids.insert(descriptor.id.as_str()) {
            return Err(PluginError::DuplicatePlugin(descriptor.id.clone()));
        }
    }
    Ok(())
}

fn validate_unique_capability_packs(packs: &[ModeCapabilityPack]) -> Result<(), PluginError> {
    let mut ids = BTreeSet::new();
    for pack in packs {
        if !ids.insert(pack.id.as_str()) {
            return Err(PluginError::DuplicateCapabilityPack(pack.id.clone()));
        }
    }
    Ok(())
}
