//! 第一方编译期插件、阶段、钩子与模式能力包契约。
//!
//! 插件通过显式 trait 注册能力与钩子，构建注册表时统一校验重复项、
//! 缺失依赖与环。本 crate 不依赖 `oc-core`，也不提供动态库 ABI。

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use oc_protocol::{ModeCapabilityPack, PluginDescriptor};
use serde::{Deserialize, Serialize};

/// 第一方插件钩子可挂载的执行阶段。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HookStage {
    /// 创建会话前执行。
    BeforeSession,
    /// 每次模型调用前执行。
    BeforeModel,
    /// 工具执行完成后执行。
    AfterTool,
    /// Agent 运行完成前执行。
    BeforeComplete,
}

impl HookStage {
    /// 固定阶段顺序，确保不同阶段的钩子不会相互穿插。
    const ORDERED: [Self; 4] = [
        Self::BeforeSession,
        Self::BeforeModel,
        Self::AfterTool,
        Self::BeforeComplete,
    ];
}

/// 单个钩子的声明与同阶段依赖关系。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HookSpec {
    /// 同一阶段内唯一的钩子名称。
    pub name: String,
    /// 钩子所属执行阶段。
    pub stage: HookStage,
    /// 必须先于本钩子执行的同阶段钩子名称。
    #[serde(default)]
    pub after: Vec<String>,
}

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

fn order_stage_hooks(stage: HookStage, hooks: Vec<HookSpec>) -> Result<Vec<HookSpec>, PluginError> {
    if hooks.is_empty() {
        return Ok(Vec::new());
    }

    // 使用 BTreeMap 保持稳定顺序，使注册结果不受哈希随机化影响。
    let mut by_name = BTreeMap::new();
    let mut normalized = Vec::with_capacity(hooks.len());
    for hook in hooks {
        if by_name
            .insert(hook.name.clone(), normalized.len())
            .is_some()
        {
            return Err(PluginError::DuplicateHook {
                stage,
                name: hook.name,
            });
        }
        normalized.push(hook);
    }

    let count = normalized.len();
    let mut indegree = vec![0usize; count];
    let mut dependents = vec![Vec::<usize>::new(); count];
    for (index, hook) in normalized.iter().enumerate() {
        let mut seen = BTreeSet::new();
        for dependency in &hook.after {
            if !seen.insert(dependency.as_str()) {
                continue;
            }
            let Some(&dependency_index) = by_name.get(dependency) else {
                return Err(PluginError::MissingDependency {
                    stage,
                    hook: hook.name.clone(),
                    missing: dependency.clone(),
                });
            };
            indegree[index] += 1;
            dependents[dependency_index].push(index);
        }
    }

    // Kahn 拓扑排序：无依赖的钩子按原始注册顺序入队，保证结果确定。
    let mut queue: VecDeque<usize> = (0..count).filter(|&index| indegree[index] == 0).collect();
    let mut ordered_indices = Vec::with_capacity(count);
    while let Some(index) = queue.pop_front() {
        ordered_indices.push(index);
        for &dependent in &dependents[index] {
            indegree[dependent] -= 1;
            if indegree[dependent] == 0 {
                queue.push_back(dependent);
            }
        }
    }

    if ordered_indices.len() != count {
        let mut remaining = BTreeSet::new();
        for (index, hook) in normalized.iter().enumerate() {
            if !ordered_indices.contains(&index) {
                remaining.insert(hook.name.clone());
            }
        }
        return Err(PluginError::CyclicDependency {
            stage,
            hooks: remaining.into_iter().collect(),
        });
    }

    let mut slots: Vec<Option<HookSpec>> = normalized.into_iter().map(Some).collect();
    Ok(ordered_indices
        .into_iter()
        .filter_map(|index| slots.get_mut(index).and_then(Option::take))
        .collect())
}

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
